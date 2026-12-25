// Written by buttermilk-rust from dispatch.bm, once: yours from now on.
// Implement the contract `LoginItem`, dispatch::LoginItem: Buttermilk calls it, and you decide what it does. Keep what each operation promises and assumes: its trait says what.
//
// macOS's own login items, through Rune (SMAppService.mainAppService for the running .app).
// An unbundled binary (cargo run) cannot register, so it reads as disabled. With
// RUNE_LOGIN_ITEM=memory (the promises' tests) Rune keeps the setting in memory instead.

use dispatch::LoginStatus;
use rune::LoginItemStatus;

pub struct LoginItemImpl;

/// The implementation `main` and the promises' tests use.
pub fn new_login_item_impl() -> LoginItemImpl {
    LoginItemImpl
}

fn from_system(status: LoginItemStatus) -> LoginStatus {
    match status {
        LoginItemStatus::Enabled => LoginStatus::LoginEnabled,
        LoginItemStatus::RequiresApproval => LoginStatus::NeedsApproval,
        _ => LoginStatus::LoginDisabled,
    }
}

impl dispatch::LoginItem for LoginItemImpl {
    fn status(&mut self) -> LoginStatus {
        let status = from_system(rune::login_item::status());
        crate::platform_log::record(&format!("login.status result={status:?}"));
        status
    }

    /// Registers the app to open at login; macOS may hold it for approval in System Settings.
    fn enable(&mut self) {
        let result = rune::login_item::enable();
        crate::platform_log::record(&format!("login.enable success={}", result.is_ok()));
        if let Err(e) = result {
            eprintln!("dispatch: couldn't register the login item: {e:?}");
        }
    }

    fn disable(&mut self) {
        let result = rune::login_item::disable();
        crate::platform_log::record(&format!("login.disable success={}", result.is_ok()));
        if let Err(e) = result {
            eprintln!("dispatch: couldn't remove the login item: {e:?}");
        }
    }
}
