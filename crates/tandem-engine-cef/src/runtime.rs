//! Process startup, the CEF message loop and shutdown.
//!
//! CEF runs several processes from one app. The browser process calls [`run_browser`].
//! Every helper process (renderer, GPU, utility) calls [`run_helper`]. On macOS these
//! are separate executables inside the app bundle, so the framework must sit at
//! `Contents/Frameworks/Chromium Embedded Framework.framework`.

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
};

use cef::*;

use crate::{CefError, browsers, startup};

/// Called once on the CEF UI thread when CEF is ready to open pages.
type OnReady = Box<dyn FnOnce() + Send>;

/// Path to the framework binary, relative to the running executable.
///
/// The browser lives in `App.app/Contents/MacOS`. Helpers live in
/// `App.app/Contents/Frameworks/App Helper.app/Contents/MacOS`.
#[cfg(target_os = "macos")]
fn framework_path(helper: bool) -> Result<PathBuf, CefError> {
    let exe = std::env::current_exe()?;
    let up = if helper { "../../.." } else { "../Frameworks" };
    let path = exe
        .parent()
        .unwrap_or(&exe)
        .join(up)
        .join("Chromium Embedded Framework.framework/Chromium Embedded Framework");
    if path.exists() {
        Ok(path)
    } else {
        Err(CefError::FrameworkMissing(path))
    }
}

/// Keeps the CEF framework loaded. Unloads on drop.
struct Framework {
    #[cfg(target_os = "macos")]
    _loader: library_loader::LibraryLoader,
}

fn load_framework(helper: bool) -> Result<Framework, CefError> {
    #[cfg(target_os = "macos")]
    let framework = {
        let path = framework_path(helper)?;
        let loader = library_loader::LibraryLoader::new(&std::env::current_exe()?, helper);
        if !loader.load() {
            return Err(CefError::FrameworkLoad(path));
        }
        Framework { _loader: loader }
    };
    #[cfg(not(target_os = "macos"))]
    let framework = {
        let _ = helper;
        Framework {}
    };
    // Pin the CEF API version this build was generated against.
    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);
    Ok(framework)
}

/// Entry point for helper processes. Returns the exit code to use.
///
/// # Errors
///
/// Fails if the CEF framework cannot be found or loaded.
pub fn run_helper() -> Result<i32, CefError> {
    let _framework = load_framework(true)?;
    let args = args::Args::new();
    // Renderers install the web notification shim. See `notify`.
    let mut app = crate::notify::helper_app();
    Ok(execute_process(
        Some(args.as_main_args()),
        Some(&mut app),
        std::ptr::null_mut(),
    ))
}

/// Runs the browser process until the last window closes, then shuts CEF down.
///
/// `may_start` runs once on the calling thread, after `NSApp` exists and before Chromium
/// opens the profile. It may show a message and wait for the human. If it returns false,
/// Chromium never starts and this returns `Ok`.
///
/// `on_ready` runs once on the CEF UI thread when pages can be opened. It must not
/// block.
///
/// `root_cache_path` is CEF's profile directory: its HTTP cache, and for now its cookies.
/// Two running shells must not share one.
///
/// Must be called from the main thread, before anything else touches `NSApp`.
///
/// # Errors
///
/// Fails if the framework is missing or CEF does not initialize.
pub fn run_browser(
    root_cache_path: &Path,
    may_start: impl FnOnce() -> bool,
    on_ready: impl FnOnce() + Send + 'static,
) -> Result<(), CefError> {
    // `execute_process` below would run a helper's work in this executable, outside the
    // sandbox and with the app's keychain access, before any setting applies.
    #[cfg(target_os = "macos")]
    if crate::switches::names_a_process_type(std::env::args_os().skip(1)) {
        return Err(CefError::Subprocess);
    }
    let _framework = startup::timed("cef load framework", || load_framework(false))?;
    crate::profile::set_root(root_cache_path);
    if let Err(error) = crate::widevine::apply(root_cache_path) {
        tracing::warn!(%error, "could not keep the widevine cdm out");
    }

    #[cfg(target_os = "macos")]
    startup::timed("cef app init", crate::mac::init_application);

    let args = args::Args::new();
    if args.as_cmd_line().is_none() {
        return Err(CefError::CommandLine);
    }
    let code = startup::timed("cef execute process", || {
        execute_process(Some(args.as_main_args()), None, std::ptr::null_mut())
    });
    if code >= 0 {
        // A subprocess was launched with the browser executable. Refused above on macOS,
        // where helpers have their own executables, but it is how CEF works elsewhere.
        tracing::warn!(code, "browser executable ran as a cef subprocess");
        return Ok(());
    }

    if !startup::timed("chromium may start", may_start) {
        return Ok(());
    }

    let ready: OnReady = Box::new(on_ready);
    let mut app = TandemApp::new(Arc::new(Mutex::new(Some(ready))));
    let settings = Settings {
        // Chromium sends each helper its sandbox policy. The helper's first library
        // applies it before any other code runs, or ends the process.
        no_sandbox: 0,
        log_severity: LogSeverity::WARNING,
        root_cache_path: CefString::from(root_cache_path.to_string_lossy().as_ref()),
        accept_language_list: CefString::from(accept_languages().as_str()),
        locale: CefString::from(locale().as_str()),
        // tandem's own Keychain item, not the one every unbranded Chromium shares.
        // Read only when `keychain::real`.
        keychain_service_name: CefString::from(crate::keychain::SERVICE),
        keychain_account_name: CefString::from(crate::keychain::ACCOUNT),
        // With a real key, Chromium reads no switch from the command line. tandem's own
        // are added after. The app reads its URLs itself. See `keychain::real`.
        command_line_args_disabled: i32::from(crate::keychain::real()),
        ..Default::default()
    };
    // On macOS `on_context_initialized` runs inside `initialize`, before the message
    // loop exists, so the first window and its pages are built here. Nothing drains
    // autorelease pools yet, and AppKit's autoreleased copies of `subviews` would
    // keep every page view alive for good. CEF reports a page closed only when its
    // view is freed, so those pages would never close.
    startup::initialize_began();
    let initialized = autoreleasepool(|| {
        initialize(
            Some(args.as_main_args()),
            Some(&settings),
            Some(&mut app),
            std::ptr::null_mut(),
        )
    });
    if initialized != 1 {
        return Err(CefError::Initialize);
    }
    startup::initialize_done();
    browsers::set_running(true);
    tracing::info!("cef initialized");

    run_message_loop();

    browsers::set_running(false);
    tracing::info!(
        elapsed_ms = browsers::quit_elapsed_ms(),
        "cef message loop ended. shutting down"
    );
    // Runs before `CefShutdown`: Chromium's teardown watchdog can end the process
    // during it, and anything after it would then never run.
    for hook in BEFORE_SHUTDOWN.with(|h| std::mem::take(&mut *h.borrow_mut())) {
        hook();
    }
    let began = std::time::Instant::now();
    let watch = crate::shutdown_watch::ShutdownWatch::start(browsers::quit_elapsed_ms());
    shutdown();
    watch.finish();
    tracing::info!(
        elapsed_ms = browsers::quit_elapsed_ms(),
        shutdown_ms = u64::try_from(began.elapsed().as_millis()).unwrap_or(u64::MAX),
        "cef shut down"
    );
    Ok(())
}

/// The languages pages see, from macOS. Empty leaves Chromium's default.
fn accept_languages() -> String {
    #[cfg(target_os = "macos")]
    return crate::languages::system_accept_list();
    #[cfg(not(target_os = "macos"))]
    String::new()
}

/// The locale pages format dates and numbers in, from macOS. Empty leaves `en-US`.
fn locale() -> String {
    #[cfg(target_os = "macos")]
    {
        let resources = framework_path(false)
            .ok()
            .and_then(|binary| binary.parent().map(|dir| dir.join("Resources")));
        let locale = resources.and_then(|dir| crate::languages::system_locale(&dir));
        tracing::info!(locale = locale.as_deref().unwrap_or("en-US"), "page locale");
        locale.unwrap_or_default()
    }
    #[cfg(not(target_os = "macos"))]
    String::new()
}

/// Asks every window to close. The message loop then ends and [`run_browser`] returns.
/// Safe to call from any thread.
pub fn request_quit() {
    browsers::request_close_all();
}

/// Makes SIGTERM quit the way Cmd+Q does, quit hooks and all, instead of through
/// Chromium's own handler. Call once on the UI thread, such as from the ready hook
/// given to [`run_browser`].
pub fn quit_on_sigterm() {
    crate::sigterm::quit_on_sigterm();
}

/// Runs `hook` on the UI thread the moment the app starts quitting, before any
/// browser is asked to close. Hooks run once, in the order added. Use them to save
/// what must be kept and to take windows off screen, so quitting looks immediate
/// while Chromium shuts down behind it. Call on the UI thread, such as from the
/// ready hook given to [`run_browser`].
pub fn on_quit(hook: impl FnOnce() + 'static) {
    browsers::add_quit_hook(Box::new(hook));
}

/// Runs `hook` on the UI thread once the message loop has ended, before
/// `CefShutdown`. Hooks run once, in the order added. Use them for the app's last
/// writes: `CefShutdown` can take seconds, and Chromium ends the process if it runs
/// past 10 s, so work left for after [`run_browser`] returns may never run. See
/// docs/performance.md. Call on the UI thread, such as from the ready hook given to
/// [`run_browser`].
pub fn before_shutdown(hook: impl FnOnce() + 'static) {
    BEFORE_SHUTDOWN.with(|h| h.borrow_mut().push(Box::new(hook)));
}

thread_local! {
    /// Hooks added by [`before_shutdown`]. Only the UI thread touches them.
    static BEFORE_SHUTDOWN: std::cell::RefCell<Vec<Box<dyn FnOnce()>>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Milliseconds since the app started quitting, for logs. `None` before then.
/// Call on the UI thread.
#[must_use]
pub fn quit_elapsed_ms() -> Option<u64> {
    browsers::quit_elapsed_ms()
}

/// Unpacked extensions to load, set by [`load_extensions`].
static EXTENSION_DIRS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();

/// Loads the unpacked extensions in `dirs` when the browser starts. Call once,
/// before [`run_browser`]. A later call does nothing.
pub fn load_extensions(dirs: Vec<PathBuf>) {
    let dirs = dirs
        .iter()
        .map(|d| d.to_string_lossy().into_owned())
        .collect();
    if EXTENSION_DIRS.set(dirs).is_err() {
        tracing::warn!("extensions were already set for this launch");
    }
}

/// The Chromium version CEF is built on, such as `156.0.8078.100`.
#[must_use]
pub fn chromium_version() -> String {
    format!(
        "{}.{}.{}.{}",
        sys::CHROME_VERSION_MAJOR,
        sys::CHROME_VERSION_MINOR,
        sys::CHROME_VERSION_BUILD,
        sys::CHROME_VERSION_PATCH
    )
}

/// Adds tandem's browser switches, then those from [`crate::switches::ENV`], then
/// the extensions to load. Features CEF already set on `command_line` are kept.
fn append_browser_switches(command_line: &mut CommandLine) {
    let present = crate::switches::FEATURE_SWITCHES
        .iter()
        .filter_map(|&name| {
            let value = CefString::from(&command_line.switch_value(Some(&CefString::from(name))))
                .to_string();
            (!value.is_empty()).then(|| crate::switches::Switch {
                name: name.to_owned(),
                value: Some(value),
            })
        })
        .collect();
    // Lets tandem's CEF prerender links in the human's tabs.
    // Lets a site's tabs share a renderer, a few at a time. Before the switches
    // from the environment, so a cap given there wins. See `share_renderers`.
    let mut extra = crate::share_renderers::switches(tandem_core::flags::SHARE_RENDERERS.is_on());
    // Lets the video capture process exit once no page needs it.
    extra.extend(crate::video_capture_release::switches(
        tandem_core::flags::RELEASE_VIDEO_CAPTURE.is_on(),
        tandem_core::flags::RELEASE_VIDEO_AFTER_ENUMERATION.is_on(),
    ));
    // Starts each shared worker in its own renderer, with tandem's CEF patch 0019.
    extra.extend(crate::shared_worker_process::switches(
        tandem_core::flags::SHARED_WORKER_PROCESS.is_on(),
    ));
    extra.extend(crate::switches::from_env());
    extra.extend(crate::link_ahead::prerender::switches(
        tandem_core::flags::PRERENDER_EARLY_PAINT.is_on(),
    ));
    // Lets an unloaded tab keep its history. See `embed::discard`.
    if crate::embed::keeps_history() {
        extra.push(crate::switches::Switch {
            name: "enable-features".to_owned(),
            value: Some(crate::embed::discard_feature().to_owned()),
        });
    }
    // Hands trackpad history swipes to the app, with tandem's CEF patch 0008.
    if tandem_core::flags::GHOST_HISTORY.is_on() {
        extra.push(crate::switches::Switch {
            name: crate::switches::HISTORY_SWIPE.to_owned(),
            value: None,
        });
    }
    // FedCM stays off unless asked for and this CEF has patch 0016. See `fedcm`.
    extra.extend(crate::fedcm::switches(crate::fedcm::enabled()));
    let switches = crate::switches::for_browser(present, extra);
    let extensions = EXTENSION_DIRS.get().map(Vec::as_slice).unwrap_or_default();
    for switch in crate::switches::with_extensions(switches, extensions) {
        tracing::info!(name = %switch.name, value = ?switch.value, "chromium switch");
        let name = CefString::from(switch.name.as_str());
        match &switch.value {
            Some(value) => command_line
                .append_switch_with_value(Some(&name), Some(&CefString::from(value.as_str()))),
            None => command_line.append_switch(Some(&name)),
        }
    }
}

wrap_app! {
    struct TandemApp {
        on_ready: Arc<Mutex<Option<OnReady>>>,
    }

    impl App {
        fn on_before_command_line_processing(
            &self,
            process_type: Option<&CefString>,
            command_line: Option<&mut CommandLine>,
        ) {
            let Some(command_line) = command_line else {
                return;
            };
            // A build that cannot keep Chromium's key in the Keychain runs on the mock
            // keychain: no prompt at each launch of a dev build, and no real key either.
            // See `keychain`.
            #[cfg(target_os = "macos")]
            if !crate::keychain::real() {
                command_line
                    .append_switch(Some(&CefString::from(crate::keychain::MOCK_SWITCH)));
            }
            // Only the browser process adds these. Helpers inherit.
            if process_type.is_none_or(|t| t.to_string().is_empty()) {
                append_browser_switches(command_line);
            }
        }

        fn browser_process_handler(&self) -> Option<BrowserProcessHandler> {
            Some(TandemBrowserProcessHandler::new(self.on_ready.clone()))
        }
    }
}

wrap_browser_process_handler! {
    struct TandemBrowserProcessHandler {
        on_ready: Arc<Mutex<Option<OnReady>>>,
    }

    impl BrowserProcessHandler {
        fn on_context_initialized(&self) {
            let ready = self
                .on_ready
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take();
            if let Some(ready) = ready {
                startup::ready_began();
                let began = std::time::Instant::now();
                ready();
                startup::ready_done(began.elapsed());
            }
        }

        // Without one, a browser Chrome makes itself, such as a DevTools tab, holds
        // the quit forever. See `stray`.
        fn default_client(&self) -> Option<Client> {
            Some(crate::stray::StrayClient::new())
        }
    }
}

/// Runs `f` inside an autorelease pool, drained when it returns.
#[cfg(target_os = "macos")]
fn autoreleasepool<R>(f: impl FnOnce() -> R) -> R {
    objc2::rc::autoreleasepool(|_| f())
}

/// Runs `f`. Only macOS has autorelease pools.
#[cfg(not(target_os = "macos"))]
fn autoreleasepool<R>(f: impl FnOnce() -> R) -> R {
    f()
}
