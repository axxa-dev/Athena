//! An extension in its sandbox: an interpreter that gives it memory of its own and the five functions of
//! [`abi`](athena_plugin_api::abi), and nothing else. There is no file, no network and no clock to reach.
use crate::{Window, out_of_turn};
use athena_plugin_api::{
    abi,
    wire::{ANSWER, ASK, Limits, Message, SHOW, Stopped},
};
use std::{fmt, io};
use wasmi::{
    Caller, Config, EnforcedLimits, Engine, Error, Linker, Memory, Module, ResourceLimiter, Store,
    TrapCode, TypedFunc,
    errors::{HostError, LimiterError},
};

/// The most functions an extension names in a table.
const MOST_NAMED: usize = 65_536;
/// Bytes of an extension's last words that are kept.
const MOST_WORDS: usize = 2048;
/// What it costs an extension to ask for something, or to show something, beside the bytes of it: the window has work
/// with each.
const ASKING: u64 = 1_000_000;

/// Why there is nothing more to do.
#[derive(Debug)]
pub enum End {
    /// The window closed its side.
    Closed,
    /// The extension had to be stopped.
    Stopped(Stopped),
    /// The window is gone in the middle of something, or says what has no meaning.
    Link(io::Error),
}

impl fmt::Display for End {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self, f)
    }
}
impl HostError for End {}

impl From<io::Error> for End {
    fn from(error: io::Error) -> Self {
        Self::Link(error)
    }
}

fn unfit(why: impl ToString) -> End {
    End::Stopped(Stopped::Unfit(why.to_string()))
}

/// An extension that is loaded.
pub struct Sandbox {
    store: Store<Host>,
    call: TypedFunc<u32, ()>,
    work: u64,
}

/// What the functions work with.
struct Host {
    window: Window,
    memory: Option<Memory>,
    room: Room,
    /// What the extension is told now.
    input: Vec<u8>,
    /// What its question was answered with.
    answer: Message,
    /// Why it says it is about to fail.
    said: Option<String>,
}

/// What the extension may take of this process.
struct Room {
    memory: usize,
    /// It wanted more.
    refused: bool,
}

impl ResourceLimiter for Room {
    fn memory_growing(
        &mut self,
        _: usize,
        desired: usize,
        _: Option<usize>,
    ) -> Result<bool, LimiterError> {
        self.refused |= desired > self.memory;
        Ok(desired <= self.memory)
    }

    fn table_growing(
        &mut self,
        _: usize,
        desired: usize,
        _: Option<usize>,
    ) -> Result<bool, LimiterError> {
        Ok(desired <= MOST_NAMED)
    }

    fn instances(&self) -> usize {
        1
    }

    fn tables(&self) -> usize {
        1
    }

    fn memories(&self) -> usize {
        1
    }
}

impl Sandbox {
    /// Checks a module and starts it. The window comes back with why that did not work.
    pub fn load(module: Vec<u8>, limits: Limits, window: Window) -> Result<Self, (End, Window)> {
        let mut config = Config::default();
        config
            .consume_fuel(true)
            .enforced_limits(EnforcedLimits::strict())
            .ignore_custom_sections(true);
        let engine = Engine::new(&config);
        let (module, linker) = match prepare(&engine, module) {
            Ok(ready) => ready,
            Err(why) => return Err((why, window)),
        };
        let room = Room {
            memory: limits.memory as usize,
            refused: false,
        };
        let host = Host {
            window,
            memory: None,
            room,
            input: Vec::new(),
            answer: Message::default(),
            said: None,
        };
        let mut store = Store::new(&engine, host);
        store.limiter(|host| &mut host.room);
        match start(&mut store, &module, &linker, limits.work) {
            Ok(call) => Ok(Self {
                store,
                call,
                work: limits.work,
            }),
            Err(why) => Err((why, store.into_data().window)),
        }
    }

    pub fn window(&mut self) -> &mut Window {
        &mut self.store.data_mut().window
    }

    pub fn into_window(self) -> Window {
        self.store.into_data().window
    }

    /// Tells the extension something, and waits until it is done with it.
    pub fn call(&mut self, input: Vec<u8>) -> Result<(), End> {
        let length = input.len() as u32;
        let host = self.store.data_mut();
        (host.input, host.room.refused) = (input, false);
        self.store.set_fuel(self.work).map_err(unfit)?;
        let ended = self.call.call(&mut self.store, length);
        ended.map_err(|error| end(error, self.store.data_mut()))
    }
}

/// Checks that a module is one of ours, and ties the functions it wants to those there are.
fn prepare(engine: &Engine, module: Vec<u8>) -> Result<(Module, Linker<Host>), End> {
    // The interpreter would read the text form too.
    if !module.starts_with(b"\0asm") {
        return Err(unfit("it is not WebAssembly"));
    }
    let module = Module::new(engine, module).map_err(unfit)?;
    let mut linker = Linker::<Host>::new(engine);
    linker
        .func_wrap(abi::MODULE, "input", input)
        .and_then(|linker| linker.func_wrap(abi::MODULE, "ask", ask))
        .and_then(|linker| linker.func_wrap(abi::MODULE, "answer", answer))
        .and_then(|linker| linker.func_wrap(abi::MODULE, "show", show))
        .and_then(|linker| linker.func_wrap(abi::MODULE, "say", say))
        .map_err(unfit)?;
    let ours = |name: &str| ["input", "ask", "answer", "show", "say"].contains(&name);
    match module
        .imports()
        .find(|one| one.module() != abi::MODULE || !ours(one.name()))
    {
        Some(other) => Err(unfit(format!(
            "it needs `{}` of `{}`, which no extension gets",
            other.name(),
            other.module()
        ))),
        None => Ok((module, linker)),
    }
}

fn start(
    store: &mut Store<Host>,
    module: &Module,
    linker: &Linker<Host>,
    work: u64,
) -> Result<TypedFunc<u32, ()>, End> {
    // A module may run something as it starts, and it is held as in any call.
    store.set_fuel(work).map_err(unfit)?;
    let instance = linker.instantiate_and_start(&mut *store, module);
    let instance = instance.map_err(|error| match end(error, store.data_mut()) {
        End::Stopped(Stopped::Failed(why)) => unfit(why),
        other => other,
    })?;
    let missing = |name: &str| unfit(format!("it does not have `{name}`"));
    let memory = instance
        .get_memory(&*store, abi::MEMORY)
        .ok_or_else(|| missing(abi::MEMORY))?;
    store.data_mut().memory = Some(memory);
    instance
        .get_typed_func(&*store, abi::CALL)
        .map_err(|_| missing(abi::CALL))
}

/// What it means that a call did not come back.
fn end(error: Error, host: &mut Host) -> End {
    let (trap, words) = (error.as_trap_code(), error.to_string());
    match error.downcast() {
        Some(end) => end,
        None if trap == Some(TrapCode::OutOfFuel) => End::Stopped(Stopped::Work),
        None if host.room.refused => End::Stopped(Stopped::Memory),
        None => End::Stopped(Stopped::Failed(host.said.take().unwrap_or(words))),
    }
}

fn link(error: io::Error) -> Error {
    Error::host(End::Link(error))
}

/// All of the extension's memory, and the host beside it.
fn memory<'c>(caller: &'c mut Caller<'_, Host>) -> Result<(&'c mut [u8], &'c mut Host), Error> {
    let memory = caller.data().memory.ok_or(TrapCode::MemoryOutOfBounds)?;
    Ok(memory.data_and_store_mut(caller))
}

/// A piece of it.
fn piece(memory: &[u8], at: u32, length: u32) -> Result<&[u8], TrapCode> {
    let rest = memory
        .get(at as usize..)
        .ok_or(TrapCode::MemoryOutOfBounds)?;
    rest.get(..length as usize)
        .ok_or(TrapCode::MemoryOutOfBounds)
}

fn write(memory: &mut [u8], at: u32, bytes: &[u8]) -> Result<(), TrapCode> {
    let rest = memory
        .get_mut(at as usize..)
        .ok_or(TrapCode::MemoryOutOfBounds)?;
    let piece = rest
        .get_mut(..bytes.len())
        .ok_or(TrapCode::MemoryOutOfBounds)?;
    piece.copy_from_slice(bytes);
    Ok(())
}

/// Counts what the window will have to do.
fn pay(caller: &mut Caller<'_, Host>, bytes: u32) -> Result<(), Error> {
    let left = caller.get_fuel()?.checked_sub(ASKING + u64::from(bytes));
    caller.set_fuel(left.ok_or(TrapCode::OutOfFuel)?)
}

fn input(mut caller: Caller<'_, Host>, at: u32) -> Result<(), Error> {
    let (memory, host) = memory(&mut caller)?;
    Ok(write(memory, at, &host.input)?)
}

fn ask(
    mut caller: Caller<'_, Host>,
    at: u32,
    length: u32,
    bytes_at: u32,
    bytes: u32,
) -> Result<u64, Error> {
    pay(&mut caller, bytes)?;
    let (memory, host) = memory(&mut caller)?;
    let (text, bytes) = (piece(memory, at, length)?, piece(memory, bytes_at, bytes)?);
    host.window.send(ASK, text, bytes).map_err(link)?;
    let answer = host.window.receive().map_err(link)?;
    let answer = answer.ok_or_else(|| Error::host(End::Closed))?;
    if answer.kind != ANSWER {
        return Err(link(out_of_turn()));
    }
    host.answer = answer;
    Ok((host.answer.text.len() as u64) << 32 | host.answer.bytes.len() as u64)
}

fn answer(mut caller: Caller<'_, Host>, at: u32, bytes_at: u32) -> Result<(), Error> {
    let (memory, host) = memory(&mut caller)?;
    let answer = std::mem::take(&mut host.answer);
    write(memory, at, &answer.text)?;
    Ok(write(memory, bytes_at, &answer.bytes)?)
}

fn show(
    mut caller: Caller<'_, Host>,
    at: u32,
    length: u32,
    bytes_at: u32,
    bytes: u32,
) -> Result<(), Error> {
    pay(&mut caller, bytes)?;
    let (memory, host) = memory(&mut caller)?;
    let (text, bytes) = (piece(memory, at, length)?, piece(memory, bytes_at, bytes)?);
    host.window.send(SHOW, text, bytes).map_err(link)
}

fn say(mut caller: Caller<'_, Host>, at: u32, length: u32) -> Result<(), Error> {
    let (memory, host) = memory(&mut caller)?;
    let words = piece(memory, at, length.min(MOST_WORDS as u32))?;
    host.said = Some(String::from_utf8_lossy(words).into_owned());
    Ok(())
}
