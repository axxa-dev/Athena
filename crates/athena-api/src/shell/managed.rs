//! Application-owned command records over the byte streams of a single PTY.
//! No login prompt, readline or local echo. Only a running program consumes raw
//! input. Output (including output from background jobs) never stops at Done.
use crate::{Sentence, sentence};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use std::hash::{BuildHasher, RandomState};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    Starting,
    Idle,
    Running,
}

/// The per-stream tag disambiguates records, not authorization. Both ends are
/// inside an already authenticated shell. No commands are derived from output.
pub struct Session {
    tag: String,
    marker: Vec<u8>,
    partial: Vec<u8>,
    phase: Phase,
}

impl Default for Session {
    fn default() -> Self {
        Self::new(RandomState::new().hash_one(0u64))
    }
}

impl Session {
    pub fn new(stream_id: u64) -> Self {
        let tag = format!("ATH{stream_id:016x}");
        let marker = format!("\x1e{tag}:").into_bytes();
        Self {
            tag,
            marker,
            partial: Vec::new(),
            phase: Phase::Starting,
        }
    }
}

impl Session {
    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// Run once, not once per command. Use the same interpreter so cd, exports,
    /// functions and jobs survive. Only this PTY's line discipline is changed.
    /// A leading blank record isolates pending stdin from the next command.
    pub fn start(&self) -> String {
        r#"exec sh -c '
exec 8<&0 9>&1
__ath_tty=$(stty -g) || exit 125
command -v base64 >/dev/null || exit 125
trap : INT
__ath_status=0
while :; do
    stty -echo <&8 || exit 125
    printf "\036@TAG@:%s\037" "$__ath_status" >&9
    __ath_data=
    while IFS= read -r __ath_record <&8; do
        case "$__ath_record" in
            @TAG@+) __ath_data= ;;
            @TAG@:*) __ath_data=$__ath_data${__ath_record#*:} ;;
            @TAG@.|@TAG@!) break ;;
        esac
    done
    case "$__ath_record" in @TAG@.|@TAG@!) ;; *) exit 0 ;; esac
    __ath_cmd=$(printf "%s" "$__ath_data" | base64 -d && printf .) || exit 125
    if [ "$__ath_record" = @TAG@! ]; then
        while IFS= read -r __ath_part <&8 && [ "$__ath_part" != . ]; do
            printf "%s\n" "$__ath_part"
        done | base64 -d | (command eval "${__ath_cmd%.}")
        __ath_status=$?
    else
        stty "$__ath_tty" <&8 || exit 125
        command eval "${__ath_cmd%.}"
        __ath_status=$?
    fi
done'"#
            .replace("@TAG@", &self.tag)
    }

    /// One complete logical request. Split below canonical tty line limits;
    /// control characters and newlines in the command are data, never keys.
    pub fn execute(
        &mut self,
        text: &str,
        send: impl FnOnce(Vec<u8>) -> Result<(), Sentence>,
    ) -> Result<(), Sentence> {
        self.execute_with_stdin(text, None, send)
    }

    /// Optional file data is framed apart from the command. It goes to stdin,
    /// never into shell syntax, command arguments, or a remote temporary file.
    pub fn execute_with_stdin(
        &mut self,
        text: &str,
        file: Option<&str>,
        send: impl FnOnce(Vec<u8>) -> Result<(), Sentence>,
    ) -> Result<(), Sentence> {
        if self.phase != Phase::Idle {
            return Err(sentence!("The session is not ready for a command"));
        }
        if text.trim().is_empty() || text.contains('\0') || text.len() > super::MAX_COMMAND {
            return Err(sentence!("Invalid or oversized command"));
        }
        let encoded = STANDARD.encode(text);
        let mut frame = format!("\n{}+\n", self.tag).into_bytes();
        for chunk in encoded.as_bytes().chunks(768) {
            frame.extend_from_slice(self.tag.as_bytes());
            frame.push(b':');
            frame.extend_from_slice(chunk);
            frame.push(b'\n');
        }
        frame.extend_from_slice(self.tag.as_bytes());
        if let Some(data) = file {
            if data.len() > 5_592_408
                || !data
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'='))
            {
                return Err(sentence!("Invalid file data"));
            }
            frame.extend_from_slice(b"!\n");
            for chunk in data.as_bytes().chunks(768) {
                frame.extend_from_slice(chunk);
                frame.push(b'\n');
            }
        }
        frame.extend_from_slice(b".\n");
        send(frame)?;
        self.phase = Phase::Running;
        Ok(())
    }

    /// A record may span arbitrary transport reads, or share a read with
    /// ordinary output on either side. Keep at most one short candidate.
    pub fn receive(&mut self, mut bytes: &[u8], mut output: impl FnMut(&[u8])) -> Option<i32> {
        let mut status = None;
        while !bytes.is_empty() {
            if self.partial.is_empty() {
                let n = bytes.iter().position(|b| *b == 0x1e).unwrap_or(bytes.len());
                if n != 0 {
                    output(&bytes[..n]);
                    bytes = &bytes[n..];
                    continue;
                }
            }
            let byte = bytes[0];
            let n = self.partial.len();
            if n < self.marker.len() && byte == self.marker[n]
                || (self.marker.len()..self.marker.len() + 3).contains(&n) && byte.is_ascii_digit()
            {
                self.partial.push(byte);
                bytes = &bytes[1..];
            } else if byte == 0x1f && n > self.marker.len() {
                let code = self.partial[self.marker.len()..]
                    .iter()
                    .fold(0i32, |a, b| a * 10 + i32::from(*b - b'0'));
                if self.phase == Phase::Running {
                    status = Some(code);
                }
                self.phase = Phase::Idle;
                self.partial.clear();
                bytes = &bytes[1..];
            } else {
                output(&self.partial);
                self.partial.clear();
            }
        }
        status
    }

    pub fn tail(&self) -> &[u8] {
        &self.partial
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fragmented_boundaries_keep_async_output_and_never_resubmit() {
        for n in 1..36 {
            let mut session = Session::default();
            let ready = format!("\x1e{}:0\x1f", session.tag);
            let mut output = Vec::new();
            for b in ready.as_bytes().chunks(n) {
                session.receive(b, |b| output.extend_from_slice(b));
            }
            assert!(
                session
                    .execute("pwd", |_| Err(sentence!("not sent")))
                    .is_err()
            );
            assert_eq!(session.phase(), Phase::Idle);
            session.execute("pwd", |_| Ok(())).unwrap();
            assert!(session.execute("pwd", |_| panic!()).is_err());
            let response = format!("out\x1e!err\x1e{}:127\x1fABCD", session.tag);
            let statuses: Vec<_> = response
                .as_bytes()
                .chunks(n)
                .filter_map(|b| session.receive(b, |b| output.extend_from_slice(b)))
                .collect();
            assert_eq!(statuses, [127]);
            assert_eq!(output, b"out\x1e!errABCD");
            assert_eq!(session.phase(), Phase::Idle);
        }
    }
}
