#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AppRunningState {
    #[default]
    NotRunning,
    Running {
        hwnd: isize,
    },
    Focused {
        hwnd: isize,
    },
}
