use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
};

pub(crate) struct ComGuard {
    should_uninitialize: bool,
}

impl ComGuard {
    pub(crate) fn new() -> windows::core::Result<Self> {
        let result = initialize_com();
        if result.is_ok() {
            Ok(Self {
                should_uninitialize: true,
            })
        } else if result == RPC_E_CHANGED_MODE {
            Ok(Self {
                should_uninitialize: false,
            })
        } else {
            Err(result.into())
        }
    }
}

impl Drop for ComGuard {
    #[expect(
        unsafe_code,
        reason = "CoUninitialize balances a successful CoInitializeEx call"
    )]
    fn drop(&mut self) {
        if self.should_uninitialize {
            // SAFETY: this guard only calls CoUninitialize after its own successful CoInitializeEx.
            unsafe { CoUninitialize() };
        }
    }
}

#[expect(
    unsafe_code,
    reason = "CoInitializeEx initializes COM for shell shortcut and icon resolution"
)]
fn initialize_com() -> windows::core::HRESULT {
    // SAFETY: null reserved pointer and a valid apartment model flag are accepted by COM initialization.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }
}
