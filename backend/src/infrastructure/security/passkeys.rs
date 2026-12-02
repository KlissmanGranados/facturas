use serde_json::Value;
use uuid::Uuid;
use webauthn_rs::prelude::{
    CredentialID, DiscoverableAuthentication, DiscoverableKey, Passkey, PasskeyRegistration,
    PublicKeyCredential, RegisterPublicKeyCredential, Url,
};
use webauthn_rs::{Webauthn, WebauthnBuilder};

use crate::application::ports::{
    PasskeyAuthenticationStart, PasskeyEngine, PasskeyRegistrationStart, PresentedCredential,
    VerifiedPasskey,
};
use crate::domain::error::{DomainResult, ErrorCode, Failure};

pub const DEFAULT_RP_ID: &str = "localhost";
pub const DEFAULT_RP_ORIGIN: &str = "http://localhost:8081";
const RP_NAME: &str = "Facturas";

#[derive(Debug, thiserror::Error)]
pub enum PasskeyConfigError {
    #[error("the WebAuthn relying party origin is not a valid URL")]
    Origin,
    #[error("the WebAuthn relying party is invalid: {0}")]
    RelyingParty(String),
}

/// `webauthn-rs` behind the [`PasskeyEngine`] port.
pub struct WebauthnEngine {
    webauthn: Webauthn,
}

impl WebauthnEngine {
    /// `rp_id` is the registrable domain the passkeys are bound to and
    /// `rp_origin` the exact origin of the web app that asks for them.
    pub fn new(rp_id: &str, rp_origin: &str) -> Result<Self, PasskeyConfigError> {
        let origin = Url::parse(rp_origin).map_err(|_| PasskeyConfigError::Origin)?;
        let webauthn = WebauthnBuilder::new(rp_id, &origin)
            .map_err(|error| PasskeyConfigError::RelyingParty(error.to_string()))?
            .rp_name(RP_NAME)
            .build()
            .map_err(|error| PasskeyConfigError::RelyingParty(error.to_string()))?;
        Ok(Self { webauthn })
    }

    /// The engine of the development defaults.
    pub fn development() -> Self {
        Self::new(DEFAULT_RP_ID, DEFAULT_RP_ORIGIN).expect("the development defaults are valid")
    }
}

/// `start_passkey_registration` leaves the resident key to the authenticator
/// ("discouraged"); passkeys that sign in without a username must be stored on
/// the device, so the options ask for it.
fn require_resident_key(options: &mut Value) {
    if let Some(selection) = options
        .pointer_mut("/publicKey/authenticatorSelection")
        .and_then(Value::as_object_mut)
    {
        selection.insert("residentKey".into(), Value::from("required"));
        selection.insert("requireResidentKey".into(), Value::from(true));
    }
}

fn authentication_failed() -> Failure {
    Failure::new(ErrorCode::PasskeyAuthenticationFailed)
}

fn parse_credential(response: &Value) -> DomainResult<PublicKeyCredential> {
    serde_json::from_value(response.clone()).map_err(|_| authentication_failed())
}

impl PasskeyEngine for WebauthnEngine {
    fn start_registration(
        &self,
        user_handle: Uuid,
        username: &str,
        display_name: &str,
        exclude: &[Vec<u8>],
    ) -> DomainResult<PasskeyRegistrationStart> {
        let exclude: Vec<CredentialID> = exclude
            .iter()
            .map(|id| CredentialID::from(id.clone()))
            .collect();
        let (creation, state) = self
            .webauthn
            .start_passkey_registration(
                user_handle,
                username,
                display_name,
                (!exclude.is_empty()).then_some(exclude),
            )
            .map_err(Failure::internal)?;
        let mut options = serde_json::to_value(creation).map_err(Failure::internal)?;
        require_resident_key(&mut options);
        Ok(PasskeyRegistrationStart {
            options,
            state: serde_json::to_value(state).map_err(Failure::internal)?,
        })
    }

    fn finish_registration(
        &self,
        response: &Value,
        state: &Value,
    ) -> DomainResult<VerifiedPasskey> {
        let response: RegisterPublicKeyCredential = serde_json::from_value(response.clone())
            .map_err(|_| Failure::new(ErrorCode::PasskeyRegistrationFailed))?;
        let state: PasskeyRegistration =
            serde_json::from_value(state.clone()).map_err(Failure::internal)?;
        let passkey: Passkey = self
            .webauthn
            .finish_passkey_registration(&response, &state)
            .map_err(|_| Failure::new(ErrorCode::PasskeyRegistrationFailed))?;
        Ok(VerifiedPasskey {
            credential_id: passkey.cred_id().as_ref().to_vec(),
            credential: serde_json::to_value(&passkey).map_err(Failure::internal)?,
        })
    }

    fn start_authentication(&self) -> DomainResult<PasskeyAuthenticationStart> {
        let (request, state) = self
            .webauthn
            .start_discoverable_authentication()
            .map_err(Failure::internal)?;
        let mut options = serde_json::to_value(request).map_err(Failure::internal)?;
        // The mediation (conditional UI or a modal prompt) is the web app's choice.
        if let Some(object) = options.as_object_mut() {
            object.remove("mediation");
        }
        Ok(PasskeyAuthenticationStart {
            options,
            state: serde_json::to_value(state).map_err(Failure::internal)?,
        })
    }

    fn identify_authentication(&self, response: &Value) -> DomainResult<PresentedCredential> {
        let credential = parse_credential(response)?;
        let (user_handle, credential_id) = self
            .webauthn
            .identify_discoverable_authentication(&credential)
            .map_err(|_| authentication_failed())?;
        Ok(PresentedCredential {
            user_handle,
            credential_id: credential_id.to_vec(),
        })
    }

    fn finish_authentication(
        &self,
        response: &Value,
        state: &Value,
        stored: &Value,
    ) -> DomainResult<Value> {
        let credential = parse_credential(response)?;
        let state: DiscoverableAuthentication =
            serde_json::from_value(state.clone()).map_err(Failure::internal)?;
        let mut passkey: Passkey =
            serde_json::from_value(stored.clone()).map_err(Failure::internal)?;
        let result = self
            .webauthn
            .finish_discoverable_authentication(
                &credential,
                state,
                &[DiscoverableKey::from(&passkey)],
            )
            .map_err(|_| authentication_failed())?;
        passkey.update_credential(&result);
        serde_json::to_value(&passkey).map_err(Failure::internal)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registration_options_ask_for_a_discoverable_credential_with_verification() {
        let engine = WebauthnEngine::development();
        let start = engine
            .start_registration(Uuid::from_u64_pair(0, 7), "ana", "Ana", &[vec![1, 2, 3]])
            .unwrap();
        let public_key = &start.options["publicKey"];
        let selection = &public_key["authenticatorSelection"];
        assert_eq!(selection["residentKey"], "required");
        assert_eq!(selection["requireResidentKey"], true);
        assert_eq!(selection["userVerification"], "required");
        assert_eq!(public_key["rp"]["id"], "localhost");
        assert_eq!(
            public_key["excludeCredentials"].as_array().unwrap().len(),
            1
        );
        assert!(public_key["challenge"].is_string());
    }

    #[test]
    fn a_mismatched_origin_or_malformed_answer_is_rejected() {
        let engine = WebauthnEngine::development();
        let start = engine
            .start_registration(Uuid::from_u64_pair(0, 7), "ana", "Ana", &[])
            .unwrap();
        let failure = engine
            .finish_registration(&serde_json::json!({"nope": true}), &start.state)
            .unwrap_err();
        assert_eq!(failure.code, ErrorCode::PasskeyRegistrationFailed);
    }

    #[test]
    fn an_origin_outside_the_relying_party_is_a_configuration_error() {
        assert!(WebauthnEngine::new("example.com", "https://evil.test").is_err());
        assert!(WebauthnEngine::new("localhost", "not a url").is_err());
    }
}
