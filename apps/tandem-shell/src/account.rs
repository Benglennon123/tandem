//! The tandem account in the app. On only with `TANDEM_ACCOUNT=1` for now. See
//! `docs/adr/0063-a-tandem-account-through-workos.md`.
//!
//! The account lives behind one lock. Network calls run on their own threads, and the
//! chrome hears the outcome on the main thread. The sign-in page opens in a tab of its
//! own. The engine hands its `tandem://` redirect to [`app_link`], which closes the tab.

use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use tandem_account::account::restore_retry_after;
use tandem_account::authorize::Screen;
use tandem_account::secrets::Keychain;
use tandem_account::workos::WorkOs;
use tandem_account::{Account, AccountError, Config, SignIn};
use tandem_core::TabId;
use tandem_engine_cef::embed::post_to_ui;
use tandem_ui_mac::model::Command;
use tandem_ui_mac::model::account::{AccountState, Problem, set_problem, set_signed_in, set_state};
use tandem_ui_mac::model::settings_page::SettingsPane;

type Live = Account<WorkOs, Keychain>;

/// The client this build signs in with. Set once at startup, before any window.
static CONFIG: OnceLock<Config> = OnceLock::new();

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
    let _ = CONFIG.set(config);
    set_state(AccountState::SignedOut);
    // The windows open after this, so their shelves lay out with the account on.
    tandem_ui_mac::mac::set_account_handler(command);
    spawn("tandem-account-restore", restore);
}

/// The account, built on first use off the main thread. `None` only when this build
/// has no client or no HTTP client could be made.
fn account() -> Option<&'static Mutex<Live>> {
    static ACCOUNT: OnceLock<Option<Mutex<Live>>> = OnceLock::new();
    ACCOUNT
        .get_or_init(|| {
            let config = CONFIG.get()?.clone();
            let auth = WorkOs::new(config)
                .map_err(|error| tracing::warn!(%error, "account off: no HTTP client"))
                .ok()?;
            let profile = tandem_core::paths::default_profile_dir();
            let secrets = Keychain::for_profile(&profile.to_string_lossy());
            Some(Mutex::new(Account::new(auth, secrets)))
        })
        .as_ref()
}

/// Picks up the session kept from last time. Offline, it tries again later, for as
/// long as tandem runs, until the session is back, ended, or replaced by a sign-in.
fn restore() {
    let Some(account) = account() else { return };
    for attempt in 0.. {
        let restored = {
            let mut account = lock(account);
            if account.user().is_some() {
                // A sign-in finished first.
                return;
            }
            account.restore().map(|user| user.map(|u| u.email.clone()))
        };
        match restored {
            Ok(Some(email)) => {
                tracing::info!(attempt, "account session restored");
                post_to_ui(move || {
                    set_problem(None);
                    set_signed_in(email);
                    changed();
                });
                return;
            }
            Ok(None) => {
                tracing::info!("account signed out");
                if attempt > 0 {
                    post_to_ui(|| {
                        set_problem(None);
                        changed();
                    });
                }
                return;
            }
            Err(error) if error.is_offline() => {
                let wait = restore_retry_after(attempt);
                tracing::info!(%error, attempt, secs = wait.as_secs(), "account session not restored yet");
                if attempt == 0 {
                    post_to_ui(|| {
                        set_problem(Some(Problem::RestoreOffline));
                        changed();
                    });
                }
                std::thread::sleep(wait);
            }
            Err(error) => {
                tracing::warn!(%error, "account session not restored");
                post_to_ui(|| {
                    set_problem(Some(Problem::Keychain));
                    changed();
                });
                return;
            }
        }
    }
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
            let Some(account) = account() else { return };
            let problem = match lock(account).sign_out() {
                Ok(()) => None,
                Err(error) => {
                    tracing::warn!(%error, "account sign-out");
                    Some(Problem::Keychain)
                }
            };
            post_to_ui(move || {
                set_problem(problem);
                set_state(AccountState::SignedOut);
                changed();
            });
        }),
        Command::ShowAccount => crate::settings::show_pane(SettingsPane::Account),
        _ => {}
    }
}

/// Opens the sign-in page in a tab of its own. Never touches the account, so it
/// never waits on a refresh in flight. A second click goes back to the open tab.
fn sign_in() {
    if let Some(tab) = pending().as_ref().map(|(tab, _)| *tab)
        && crate::chrome::show_own_tab(tab)
    {
        tracing::info!(%tab, "account sign-in tab shown again");
        return;
    }
    let Some(config) = CONFIG.get() else {
        tracing::info!("account off");
        return;
    };
    let sign_in = match SignIn::start(config, Screen::SignIn) {
        Ok(sign_in) => sign_in,
        Err(error) => {
            tracing::warn!(%error, "account sign-in");
            set_problem(Some(Problem::SignInFailed));
            crate::settings::refresh();
            return;
        }
    };
    let Some(tab) = crate::chrome::open_own_tab(sign_in.url.as_str()) else {
        tracing::warn!("account sign-in: no window for its tab");
        return;
    };
    tracing::info!(%tab, "account sign-in tab open");
    *pending() = Some((tab, sign_in));
    set_problem(None);
    // The pane's button waits for no reply: closing the tab leaves it usable.
    crate::settings::refresh();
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
        let Some(account) = account() else { return };
        let signed_in = lock(account)
            .finish_sign_in(&sign_in, &redirect)
            .map(|user| user.email.clone());
        let outcome = signed_in.map_err(|error| {
            tracing::warn!(%error, "account sign-in");
            sign_in_problem(&error)
        });
        // Either way the Account pane shows how it went: who is signed in, or why not.
        post_to_ui(move || {
            match outcome {
                Ok(email) => {
                    set_problem(None);
                    set_signed_in(email);
                }
                Err(problem) => set_problem(Some(problem)),
            }
            crate::settings::show_pane(SettingsPane::Account);
            changed();
        });
    });
}

/// What the Account pane says about a sign-in that failed.
fn sign_in_problem(error: &AccountError) -> Problem {
    match error {
        AccountError::Network(_) => Problem::SignInOffline,
        AccountError::Refused { code, .. } if code == "access_denied" => Problem::SignInCancelled,
        AccountError::Keychain(_) => Problem::Keychain,
        _ => Problem::SignInFailed,
    }
}

/// A fresh access token for tandem's own services, refreshing if needed. Blocking:
/// call it off the main thread.
#[allow(dead_code)] // Sync calls this once it lands.
pub(crate) fn access_token() -> Result<String, AccountError> {
    let account = account().ok_or(AccountError::SignedOut)?;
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
