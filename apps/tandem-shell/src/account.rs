//! The tandem account in the app. On only with `TANDEM_ACCOUNT=1` for now. See
//! `docs/adr/0063-a-tandem-account-through-workos.md`.
//!
//! The account lives behind one lock. Network calls run on their own threads, and the
//! chrome hears the outcome on the main thread. The sign-in page opens in a tab of its
//! own. The engine hands its `tandem://` redirect to [`app_link`], which closes the tab.

use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use tandem_account::authorize::Screen;
use tandem_account::secrets::Keychain;
use tandem_account::workos::WorkOs;
use tandem_account::{Account, AccountError, Config, SignIn};
use tandem_core::TabId;
use tandem_engine_cef::embed::post_to_ui;
use tandem_ui_mac::model::Command;
use tandem_ui_mac::model::account::{AccountState, set_signed_in, set_state};
use tandem_ui_mac::model::settings_page::SettingsPane;

type Live = Account<WorkOs, Keychain>;

static ACCOUNT: OnceLock<Mutex<Live>> = OnceLock::new();

/// Turns the account on when the flag asks, and picks up a kept session in the
/// background. Call once at startup on the main thread.
pub(crate) fn start() {
    if !tandem_account::enabled() {
        return;
    }
    let config = match Config::built_in() {
        Ok(config) => config,
        Err(error) => {
            tracing::warn!(%error, "account off: no client");
            return;
        }
    };
    set_state(AccountState::SignedOut);
    // The windows open after this, so their shelves lay out with the account on.
    tandem_ui_mac::mac::set_account_handler(command);
    spawn("tandem-account-restore", move || {
        let auth = match WorkOs::new(config.clone()) {
            Ok(auth) => auth,
            Err(error) => {
                tracing::warn!(%error, "account off: no HTTP client");
                return;
            }
        };
        let profile = tandem_core::paths::default_profile_dir();
        let secrets = Keychain::for_profile(&profile.to_string_lossy());
        let account = ACCOUNT.get_or_init(|| Mutex::new(Account::new(config, auth, secrets)));
        let restored = lock(account)
            .restore()
            .map(|user| user.map(|u| u.email.clone()));
        match restored {
            Ok(Some(email)) => {
                tracing::info!("account session restored");
                post_to_ui(move || {
                    set_signed_in(email);
                    changed();
                });
            }
            Ok(None) => tracing::info!("account signed out"),
            Err(error) => tracing::warn!(%error, "account session not restored yet"),
        }
    });
}

/// The account changed: the settings pane and every window's shelf show it.
/// Main thread.
fn changed() {
    crate::settings::refresh();
    crate::chrome::each_window(tandem_ui_mac::mac::BrowserChrome::account_changed);
}

/// Runs [`Command::SignIn`], [`Command::SignOut`] or [`Command::ShowAccount`]. Main thread.
fn command(command: Command) {
    match command {
        Command::SignIn => sign_in(),
        Command::SignOut => spawn("tandem-account-sign-out", || {
            let Some(account) = ACCOUNT.get() else { return };
            if let Err(error) = lock(account).sign_out() {
                tracing::warn!(%error, "account sign-out");
            }
            post_to_ui(|| {
                set_state(AccountState::SignedOut);
                changed();
            });
        }),
        Command::ShowAccount => crate::settings::show_pane(SettingsPane::Account),
        _ => {}
    }
}

fn sign_in() {
    let Some(account) = ACCOUNT.get() else {
        tracing::info!("account not ready yet");
        return;
    };
    // Never wait on the lock here: a refresh may hold it over the network.
    let started = match account.try_lock() {
        Ok(account) => account.start_sign_in(Screen::SignIn),
        Err(_) => {
            tracing::info!("account busy, sign-in not started");
            return;
        }
    };
    let sign_in = match started {
        Ok(sign_in) => sign_in,
        Err(error) => {
            tracing::warn!(%error, "account sign-in");
            return;
        }
    };
    let Some(tab) = crate::chrome::open_own_tab(sign_in.url.as_str()) else {
        tracing::warn!("account sign-in: no window for its tab");
        return;
    };
    tracing::info!(%tab, "account sign-in tab open");
    *pending() = Some((tab, sign_in));
}

/// The sign-in waiting for its redirect, and the tab it runs in.
fn pending() -> std::sync::MutexGuard<'static, Option<(TabId, SignIn)>> {
    static PENDING: Mutex<Option<(TabId, SignIn)>> = Mutex::new(None);
    PENDING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A page went to a `tandem://` link. Finishes the sign-in when it is that sign-in's
/// redirect, in its tab. Main thread.
pub(crate) fn app_link(tab: TabId, url: &str) {
    let sign_in = {
        let mut pending = pending();
        match pending.take() {
            Some((at, sign_in)) if at == tab => sign_in,
            other => {
                *pending = other;
                tracing::info!(%tab, "tandem link outside a sign-in, ignored");
                return;
            }
        }
    };
    crate::chrome::close_own_tab(tab);
    let redirect = url.to_owned();
    spawn("tandem-account-sign-in", move || {
        let Some(account) = ACCOUNT.get() else { return };
        let signed_in = lock(account)
            .finish_sign_in(&sign_in, &redirect)
            .map(|user| user.email.clone());
        match signed_in {
            // Show the human it worked: the Account pane, with who is signed in.
            Ok(email) => {
                post_to_ui(move || {
                    set_signed_in(email);
                    crate::settings::show_pane(SettingsPane::Account);
                    changed();
                });
            }
            Err(error) => {
                tracing::warn!(%error, "account sign-in");
                post_to_ui(crate::settings::refresh);
            }
        }
    });
}

/// A fresh access token for tandem's own services, refreshing if needed. Blocking:
/// call it off the main thread.
#[allow(dead_code)] // Sync calls this once it lands.
pub(crate) fn access_token() -> Result<String, AccountError> {
    let account = ACCOUNT.get().ok_or(AccountError::SignedOut)?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    lock(account).access_token(now)
}

fn lock(account: &Mutex<Live>) -> std::sync::MutexGuard<'_, Live> {
    account
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn spawn(name: &str, f: impl FnOnce() + Send + 'static) {
    if let Err(error) = std::thread::Builder::new().name(name.to_owned()).spawn(f) {
        tracing::warn!(%error, name, "account thread did not start");
    }
}
