//! What is kept of the times a program of Athena's failed, in words. The files are `incidents`' own.
use athena_api::{Sentence, sentence};
use incidents::{Kind, Report, Status, Unavailable};

/// The setting that has the programs watched for crashes.
pub const CAPTURE: &str = "crash_capture";
/// What watches them, beside each of them.
pub const HELPER: &str = "athena-diag";

/// A program, by what its reports call it.
pub fn program(name: &str) -> Sentence {
    match name {
        "athena-daemon" => sentence!("The background service"),
        "athena-serve" => sentence!("athena serve"),
        "athena-desktop" => sentence!("The window"),
        "athena-lend" => sentence!("The terminal in other applications"),
        "athena-phone" => sentence!("Athena"),
        other => Sentence::quoted(other),
    }
}

/// What happened.
pub fn what(report: &Report) -> Sentence {
    let program = program(&report.program);
    match report.kind {
        Kind::Crash => sentence!("{program} crashed", program = program),
        Kind::Hang => sentence!("{program} did not answer", program = program),
        Kind::Panic => sentence!("{program} had an error of its own", program = program),
    }
}

/// How much is kept of it: "12 KiB".
pub fn size(report: &Report) -> String {
    match report.bytes {
        bytes if bytes < 1 << 20 => format!("{} KiB", bytes.div_ceil(1024)),
        bytes => format!("{:.1} MiB", bytes as f64 / f64::from(1 << 20)),
    }
}

/// One time the system ended Athena, as Android remembers it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ending {
    /// Seconds since the epoch.
    pub at: u64,
    pub what: Sentence,
    /// What Android adds, in its own words.
    pub detail: Option<String>,
}

/// The endings Android tells of, as `Endings.java` writes them: the second, the reason and the status as Android numbers
/// them, and its words, a line for each. A line that is none is left out.
pub fn endings(told: &str) -> Vec<Ending> {
    let one = |line: &str| {
        let mut fields = line.splitn(4, '\t');
        let at = fields.next()?.parse().ok()?;
        let reason: i32 = fields.next()?.parse().ok()?;
        let status: i32 = fields.next()?.parse().ok()?;
        let detail = fields.next().map(str::trim).filter(|said| !said.is_empty());
        // The numbers of `ApplicationExitInfo`.
        let what = match reason {
            1 => sentence!("It ended by itself"),
            2 => sentence!("The system ended it with signal {number}", number = status),
            3 => sentence!("Android needed the memory"),
            4 | 5 => sentence!("It crashed"),
            6 => sentence!("It did not answer, so Android ended it"),
            7 => sentence!("It could not start"),
            8 => sentence!("One of its permissions was changed"),
            9 => sentence!("Android found that it used too much"),
            10 => sentence!("It was closed or stopped by its person"),
            11 => sentence!("The profile it is in was stopped"),
            12 => sentence!("Something it needs ended"),
            14 => sentence!("It was frozen when it had to answer"),
            15 => sentence!("The app was turned off or changed"),
            16 => sentence!("It was updated"),
            _ => sentence!("Android ended it"),
        };
        Some(Ending {
            at,
            what,
            detail: detail.map(str::to_owned),
        })
    };
    told.lines().filter_map(one).collect()
}

/// How the watching of a program for crashes stands.
pub fn state(status: Status) -> Sentence {
    match status {
        Status::Off => sentence!("Not watched"),
        Status::Starting => sentence!("Starting…"),
        Status::Watching => sentence!("Watched"),
        Status::Unavailable(Unavailable::System) => sentence!("Not on this system"),
        Status::Unavailable(Unavailable::Missing) => sentence!("athena-diag is not installed"),
        Status::Unavailable(Unavailable::NotStarted) => sentence!("athena-diag did not start"),
        Status::Unavailable(Unavailable::Refused) => sentence!("Refused by the system"),
        Status::Unavailable(Unavailable::Ended) => sentence!("athena-diag ended by itself"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_android_tells_is_said_in_words_and_what_is_no_ending_is_left_out() {
        let told = "1766850000\t3\t0\t\n1766840000\t13\t0\tOneKeyClean\nnonsense\n1766830000\t2\t9\t \n7\t99\t0\tnew\n";
        let said: Vec<_> = endings(told)
            .into_iter()
            .map(|ending| (ending.at, ending.what.to_string(), ending.detail))
            .collect();
        let detail = |words: &str| Some(words.to_owned());
        assert_eq!(
            said,
            [
                (1_766_850_000, "Android needed the memory".to_owned(), None),
                (
                    1_766_840_000,
                    "Android ended it".to_owned(),
                    detail("OneKeyClean")
                ),
                (
                    1_766_830_000,
                    "The system ended it with signal 9".to_owned(),
                    None
                ),
                (7, "Android ended it".to_owned(), detail("new")),
            ]
        );
        assert!(endings("").is_empty());
    }

    #[test]
    fn a_report_says_who_failed_and_how_much_is_kept() {
        let report = |bytes| Report {
            name: "hang-athena-desktop-1".into(),
            kind: Kind::Hang,
            program: "athena-desktop".into(),
            at: 1,
            bytes,
            text: true,
            dump: false,
        };
        assert_eq!(what(&report(1)).to_string(), "The window did not answer");
        let sizes = [1, 1024, 1025, (1 << 20) + (1 << 19)].map(|bytes| size(&report(bytes)));
        assert_eq!(sizes, ["1 KiB", "1 KiB", "2 KiB", "1.5 MiB"]);
    }
}
