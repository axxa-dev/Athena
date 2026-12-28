//! Local diagnostics contract. No free-form strings or device identifiers.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Event {
    Started,
    Ready,
    ServiceConnected,
    ServiceDisconnected,
    WindowAttached,
    PreferencesSaved,
    RequestFailed,
    ShellOpened,
    ShellUnavailable,
    Vulkan,
    OpenGl,
    Software,
    RendererFallback,
    EmulatedAdapter,
    HostStarted,
    HostStopped,
    ConnectionRequested,
    CommandStarted,
    CommandFailed,
    SlowRefresh,
    SlowFrame,
    Metal,
    /// The window took far too long over one thing.
    NoAnswer,
    CaptureOn,
    CaptureOff,
    ReportsDeleted,
}
impl Event {
    pub fn label(self) -> &'static str {
        match self {
            Self::Started => "Session started",
            Self::Ready => "Service ready",
            Self::WindowAttached => "Window attached",
            Self::ServiceConnected => "Service connected",
            Self::ServiceDisconnected => "Service disconnected",
            Self::PreferencesSaved => "Preferences saved",
            Self::RequestFailed => "Request failed",
            Self::ShellOpened => "Shell stream requested",
            Self::ShellUnavailable => "Shell unavailable",
            Self::Metal => "Metal active",
            Self::Vulkan => "Vulkan active",
            Self::OpenGl => "OpenGL active",
            Self::Software => "Software active",
            Self::RendererFallback => "Renderer fallback",
            Self::EmulatedAdapter => "CPU graphics driver",
            Self::HostStarted => "Host enabled",
            Self::HostStopped => "Host disabled",
            Self::ConnectionRequested => "Connection requested",
            Self::CommandStarted => "Command submitted",
            Self::CommandFailed => "Command failed",
            Self::SlowRefresh => "Data refresh over 250 ms",
            Self::SlowFrame => "Frame over 100 ms",
            Self::NoAnswer => "No answer",
            Self::CaptureOn => "Crash capture on",
            Self::CaptureOff => "Crash capture off",
            Self::ReportsDeleted => "Crash reports deleted",
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Entry {
    pub elapsed_ms: u64,
    pub kind: Event,
    pub count: u32,
}
#[derive(Default, Clone, Debug, Serialize, Deserialize)]
pub struct Report {
    pub elapsed_ms: u64,
    pub cpu_ms: Option<u64>,
    pub requests: u64,
    pub refreshes: u64,
    pub timeline: Vec<Entry>,
}
