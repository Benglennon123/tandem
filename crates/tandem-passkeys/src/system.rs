//! Runs a [`Ceremony`] through Apple's AuthenticationServices browser API. macOS only.
//!
//! The system draws the passkey sheet over the browser window and keeps every key in
//! iCloud Keychain. tandem only sees what WebAuthn hands the page anyway: credential
//! IDs, signatures, `clientDataJSON` and the attestation object.
//!
//! Everything runs on the main thread. The calls need the
//! `com.apple.developer.web-browser.public-key-credential` entitlement. Check
//! [`entitled`] first. Without it the system fails every request.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{
    AnyThread as _, DefinedClass as _, MainThreadMarker, MainThreadOnly, Message as _,
    define_class, msg_send,
};
use objc2_app_kit::NSWindow;
use objc2_authentication_services::{
    ASAuthorization, ASAuthorizationController, ASAuthorizationControllerDelegate,
    ASAuthorizationControllerPresentationContextProviding, ASAuthorizationError,
    ASAuthorizationErrorDomain, ASAuthorizationPlatformPublicKeyCredentialAssertion,
    ASAuthorizationPlatformPublicKeyCredentialDescriptor,
    ASAuthorizationPlatformPublicKeyCredentialProvider,
    ASAuthorizationPlatformPublicKeyCredentialRegistration,
    ASAuthorizationPublicKeyCredentialAssertion,
    ASAuthorizationPublicKeyCredentialAssertionRequest,
    ASAuthorizationPublicKeyCredentialAttachment, ASAuthorizationPublicKeyCredentialRegistration,
    ASAuthorizationPublicKeyCredentialRegistrationRequest, ASAuthorizationRequest,
    ASAuthorizationWebBrowserPlatformPublicKeyCredentialAssertionRequest,
    ASAuthorizationWebBrowserPlatformPublicKeyCredentialProvider,
    ASAuthorizationWebBrowserPlatformPublicKeyCredentialRegistrationRequest,
    ASAuthorizationWebBrowserPublicKeyCredentialManager,
    ASAuthorizationWebBrowserPublicKeyCredentialManagerAuthorizationState as AuthState,
    ASPublicKeyCredential, ASPublicKeyCredentialClientData,
};
use objc2_core_foundation::{CFBoolean, CFString};
use objc2_foundation::{NSArray, NSData, NSError, NSOperationQueue, NSString};
use objc2_security::SecTask;

use crate::PasskeysError;
use crate::ceremony::{Assertion, Ceremony, ClientData, Registration};
use crate::response::{AssertionResult, Attachment, RegistrationResult};

/// The managed entitlement Apple grants to browsers. See ADR 0011.
pub const ENTITLEMENT: &str = "com.apple.developer.web-browser.public-key-credential";

/// What a finished ceremony hands back: the page's JSON, or the error to raise.
pub type Outcome = Result<serde_json::Value, PasskeysError>;

/// Called once on the main thread when a ceremony ends.
pub type Done = Box<dyn FnOnce(Outcome)>;

/// True if this process is signed with [`ENTITLEMENT`].
#[must_use]
pub fn entitled() -> bool {
    // SAFETY: SecTaskCreateFromSelf takes no input. A null allocator means the default.
    let Some(task) = (unsafe { SecTask::from_self(None) }) else {
        return false;
    };
    let key = CFString::from_static_str(ENTITLEMENT);
    // SAFETY: `key` is a valid CFString and a null error pointer is allowed.
    let value = unsafe { task.value_for_entitlement(&key, std::ptr::null_mut()) };
    value
        .as_deref()
        .and_then(|v| v.downcast_ref::<CFBoolean>())
        .is_some_and(CFBoolean::as_bool)
}

/// Identifies a running ceremony, so it can be cancelled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Handle(u64);

/// A ceremony waiting for the human's permission, or running in the system sheet.
struct Pending {
    ceremony: Option<Ceremony>,
    window: Retained<NSWindow>,
    done: Option<Done>,
    controller: Option<Retained<ASAuthorizationController>>,
    delegate: Option<Retained<CeremonyDelegate>>,
}

thread_local! {
    static PENDING: RefCell<HashMap<u64, Pending>> = RefCell::new(HashMap::new());
    static NEXT: Cell<u64> = const { Cell::new(1) };
}

/// Starts a ceremony. The system sheet appears over `window`.
///
/// The first time, macOS asks the human whether tandem may use their passkeys. If they
/// said no before, `done` gets [`PasskeysError::NotAllowed`] without a sheet.
pub fn run(_mtm: MainThreadMarker, ceremony: Ceremony, window: &NSWindow, done: Done) -> Handle {
    let id = NEXT.with(|n| {
        let id = n.get();
        n.set(id + 1);
        id
    });
    PENDING.with(|p| {
        p.borrow_mut().insert(
            id,
            Pending {
                ceremony: Some(ceremony),
                window: window.retain(),
                done: Some(done),
                controller: None,
                delegate: None,
            },
        );
    });
    // SAFETY: plain object creation and a property read.
    let manager = unsafe { ASAuthorizationWebBrowserPublicKeyCredentialManager::new() };
    let state = unsafe { manager.authorizationStateForPlatformCredentials() };
    tracing::debug!(%id, state = state.0, "passkey access state");
    if state == AuthState::NotDetermined {
        // The completion may run on any queue. Hop back to the main thread by ID.
        let block = RcBlock::new(move |state: AuthState| {
            let main = RcBlock::new(move || after_permission(id, state));
            // SAFETY: the block only captures an ID and a state value.
            unsafe { NSOperationQueue::mainQueue().addOperationWithBlock(&main) };
        });
        // SAFETY: the block lives as long as the system needs it. It only captures an ID.
        unsafe { manager.requestAuthorizationForPublicKeyCredentials(&block) };
    } else {
        after_permission(id, state);
    }
    Handle(id)
}

/// Cancels a ceremony. Its `done` gets [`PasskeysError::Abort`].
pub fn cancel(_mtm: MainThreadMarker, handle: Handle) {
    let controller = PENDING.with(|p| p.borrow().get(&handle.0).and_then(|e| e.controller.clone()));
    match controller {
        // SAFETY: the controller is alive in PENDING. Its delegate reports the cancel.
        Some(controller) => unsafe { controller.cancel() },
        None => finish(
            handle.0,
            Err(PasskeysError::Abort("the page cancelled".into())),
        ),
    }
}

/// Ends a ceremony: forgets it and calls its `done`.
fn finish(id: u64, outcome: Outcome) {
    let entry = PENDING.with(|p| p.borrow_mut().remove(&id));
    if let Some(done) = entry.and_then(|mut e| e.done.take()) {
        done(outcome);
    }
}

fn after_permission(id: u64, state: AuthState) {
    if state != AuthState::Authorized {
        tracing::info!(%id, state = state.0, "passkeys not allowed for tandem");
        finish(
            id,
            Err(PasskeysError::NotAllowed(
                "tandem is not allowed to use your passkeys. Allow it in System Settings".into(),
            )),
        );
        return;
    }
    let Some(mtm) = MainThreadMarker::new() else {
        finish(id, Err(PasskeysError::NotAllowed("internal error".into())));
        return;
    };
    let taken = PENDING.with(|p| {
        p.borrow_mut()
            .get_mut(&id)
            .and_then(|e| Some((e.ceremony.take()?, e.window.clone())))
    });
    let Some((ceremony, window)) = taken else {
        return;
    };
    let cred_props = matches!(&ceremony, Ceremony::Create(r) if r.cred_props);
    let request = build_request(&ceremony);
    let delegate = CeremonyDelegate::new(mtm, id, window, cred_props);
    let requests = NSArray::from_retained_slice(&[request]);
    // SAFETY: the controller and delegate stay alive in PENDING until the delegate is
    // called. AuthenticationServices calls it on the main thread.
    let controller = unsafe {
        let controller = ASAuthorizationController::initWithAuthorizationRequests(
            ASAuthorizationController::alloc(),
            &requests,
        );
        controller.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        controller.setPresentationContextProvider(Some(ProtocolObject::from_ref(&*delegate)));
        controller
    };
    PENDING.with(|p| {
        if let Some(entry) = p.borrow_mut().get_mut(&id) {
            entry.controller = Some(controller.clone());
            entry.delegate = Some(delegate);
        }
    });
    tracing::info!(%id, rp = ceremony.rp_id(), "passkey sheet requested");
    // SAFETY: configured above. The delegate gets exactly one completion.
    unsafe { controller.performRequests() };
}

fn client_data(client: &ClientData) -> Retained<ASPublicKeyCredentialClientData> {
    let challenge = NSData::with_bytes(&client.challenge);
    let origin = NSString::from_str(&client.origin);
    // SAFETY: plain value object setup.
    unsafe {
        let data = ASPublicKeyCredentialClientData::initWithChallenge_origin(
            ASPublicKeyCredentialClientData::alloc(),
            &challenge,
            &origin,
        );
        if let Some(top) = &client.top_origin {
            data.setTopOrigin(Some(&NSString::from_str(top)));
        }
        data
    }
}

fn build_request(ceremony: &Ceremony) -> Retained<ASAuthorizationRequest> {
    match ceremony {
        Ceremony::Create(reg) => registration_request(reg),
        Ceremony::Get(get) => assertion_request(get),
    }
}

fn provider(rp_id: &str) -> Retained<ASAuthorizationPlatformPublicKeyCredentialProvider> {
    // SAFETY: plain object creation.
    unsafe {
        ASAuthorizationPlatformPublicKeyCredentialProvider::initWithRelyingPartyIdentifier(
            ASAuthorizationPlatformPublicKeyCredentialProvider::alloc(),
            &NSString::from_str(rp_id),
        )
    }
}

fn descriptors(
    ids: &[Vec<u8>],
) -> Retained<NSArray<ASAuthorizationPlatformPublicKeyCredentialDescriptor>> {
    let items: Vec<_> = ids
        .iter()
        .map(|id| {
            // SAFETY: plain object creation.
            unsafe {
                ASAuthorizationPlatformPublicKeyCredentialDescriptor::initWithCredentialID(
                    ASAuthorizationPlatformPublicKeyCredentialDescriptor::alloc(),
                    &NSData::with_bytes(id),
                )
            }
        })
        .collect();
    NSArray::from_retained_slice(&items)
}

fn registration_request(reg: &Registration) -> Retained<ASAuthorizationRequest> {
    let provider = provider(&reg.rp_id);
    // SAFETY: the provider builds a request from valid Foundation objects. Setters take
    // copies.
    unsafe {
        let request = provider.createCredentialRegistrationRequestWithClientData_name_userID(
            &client_data(&reg.client),
            &NSString::from_str(&reg.user_name),
            &NSData::with_bytes(&reg.user_id),
        );
        request.setUserVerificationPreference(&NSString::from_str(reg.user_verification.as_str()));
        if !reg.exclude.is_empty() {
            request.setExcludedCredentials(Some(&descriptors(&reg.exclude)));
        }
        request.setShouldShowHybridTransport(true);
        Retained::into_super(request)
    }
}

fn assertion_request(get: &Assertion) -> Retained<ASAuthorizationRequest> {
    let provider = provider(&get.rp_id);
    // SAFETY: as in `registration_request`.
    unsafe {
        let request =
            provider.createCredentialAssertionRequestWithClientData(&client_data(&get.client));
        request.setUserVerificationPreference(&NSString::from_str(get.user_verification.as_str()));
        if !get.allow.is_empty() {
            request.setAllowedCredentials(&descriptors(&get.allow));
        }
        request.setShouldShowHybridTransport(true);
        Retained::into_super(request)
    }
}

fn attachment(value: ASAuthorizationPublicKeyCredentialAttachment) -> Attachment {
    if value == ASAuthorizationPublicKeyCredentialAttachment::CrossPlatform {
        Attachment::CrossPlatform
    } else {
        Attachment::Platform
    }
}

/// Reads the system's credential into the page's JSON.
fn outcome(authorization: &ASAuthorization, cred_props: bool) -> Outcome {
    // SAFETY: reading properties of the object the system just returned.
    let credential = unsafe { authorization.credential() };
    let credential: &AnyObject = credential.as_ref();
    if let Some(reg) =
        credential.downcast_ref::<ASAuthorizationPlatformPublicKeyCredentialRegistration>()
    {
        // SAFETY: as above.
        let result = unsafe {
            let attestation = reg.rawAttestationObject().ok_or_else(|| {
                PasskeysError::NotAllowed("the system returned no attestation".into())
            })?;
            RegistrationResult {
                credential_id: reg.credentialID().to_vec(),
                client_data_json: reg.rawClientDataJSON().to_vec(),
                attestation_object: attestation.to_vec(),
                attachment: attachment(reg.attachment()),
            }
        };
        return Ok(result.to_json(cred_props));
    }
    if let Some(assertion) =
        credential.downcast_ref::<ASAuthorizationPlatformPublicKeyCredentialAssertion>()
    {
        // SAFETY: as above.
        let result = unsafe {
            let user = assertion.userID().to_vec();
            AssertionResult {
                credential_id: assertion.credentialID().to_vec(),
                client_data_json: assertion.rawClientDataJSON().to_vec(),
                authenticator_data: assertion.rawAuthenticatorData().to_vec(),
                signature: assertion.signature().to_vec(),
                user_handle: (!user.is_empty()).then_some(user),
                attachment: attachment(assertion.attachment()),
            }
        };
        return Ok(result.to_json());
    }
    Err(PasskeysError::NotAllowed(
        "the system returned an unexpected credential".into(),
    ))
}

/// Maps an `ASAuthorizationError` to what the page sees.
fn failure(error: &NSError) -> PasskeysError {
    // SAFETY: reading an extern static string.
    let domain = unsafe { ASAuthorizationErrorDomain };
    if *error.domain() == *domain {
        let code = ASAuthorizationError(error.code());
        if code == ASAuthorizationError::MatchedExcludedCredential {
            return PasskeysError::InvalidState(
                "a passkey for this account is already saved".into(),
            );
        }
        if code == ASAuthorizationError::Canceled {
            return PasskeysError::NotAllowed("the request was cancelled".into());
        }
    }
    tracing::info!(code = error.code(), domain = %error.domain(), "passkey request failed");
    PasskeysError::NotAllowed("the passkey request did not complete".into())
}

struct DelegateIvars {
    id: u64,
    window: Retained<NSWindow>,
    cred_props: bool,
}

define_class!(
    // SAFETY: NSObject may be subclassed. The methods match the protocol signatures and
    // the ivars need no special drop handling.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TandemPasskeyCeremony"]
    #[ivars = DelegateIvars]
    struct CeremonyDelegate;

    unsafe impl NSObjectProtocol for CeremonyDelegate {}

    unsafe impl ASAuthorizationControllerDelegate for CeremonyDelegate {
        #[unsafe(method(authorizationController:didCompleteWithAuthorization:))]
        fn did_complete(
            &self,
            _controller: &ASAuthorizationController,
            authorization: &ASAuthorization,
        ) {
            let ivars = self.ivars();
            finish(ivars.id, outcome(authorization, ivars.cred_props));
        }

        #[unsafe(method(authorizationController:didCompleteWithError:))]
        fn did_fail(&self, _controller: &ASAuthorizationController, error: &NSError) {
            finish(self.ivars().id, Err(failure(error)));
        }
    }

    unsafe impl ASAuthorizationControllerPresentationContextProviding for CeremonyDelegate {
        #[unsafe(method_id(presentationAnchorForAuthorizationController:))]
        fn anchor(&self, _controller: &ASAuthorizationController) -> Retained<NSWindow> {
            self.ivars().window.clone()
        }
    }
);

impl CeremonyDelegate {
    fn new(
        mtm: MainThreadMarker,
        id: u64,
        window: Retained<NSWindow>,
        cred_props: bool,
    ) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(DelegateIvars {
            id,
            window,
            cred_props,
        });
        // SAFETY: NSObject's init.
        unsafe { msg_send![super(this), init] }
    }
}
