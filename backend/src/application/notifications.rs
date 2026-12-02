use crate::application::ports::{EmailMessage, Mailer, SettingsRepository};
use crate::domain::mfa::CODE_TTL_MINUTES;
use crate::domain::settings::Language;

pub enum Notice<'a> {
    VerifyEmail { code: &'a str },
    MfaRecoveryCode { code: &'a str },
    MfaDisableCode { code: &'a str },
    MfaEnabled,
    MfaDisabled,
    MfaRecoveryLogin,
    AccountDeactivated,
    AccountReactivated,
    PasswordResetByAdmin,
    AdminGranted,
    AdminRevoked,
}

/// Tells an account's owner about a change made by someone else, in the
/// account language. A missing mailer or a failed delivery never fails the
/// operation that caused the notice.
pub async fn notify_account(
    mailer: &dyn Mailer,
    settings: &dyn SettingsRepository,
    user_id: i64,
    email: Option<&str>,
    notice: Notice<'_>,
) {
    let Some(email) = email else { return };
    if !mailer.available() {
        return;
    }
    let language = settings
        .find(user_id)
        .await
        .ok()
        .flatten()
        .unwrap_or_default()
        .locale;
    if let Err(failure) = mailer.send(compose(email, language, &notice)).await {
        tracing::warn!(code = %failure.code, "account notification was not delivered");
    }
}

pub fn compose(to: &str, language: Language, notice: &Notice<'_>) -> EmailMessage {
    let (subject, body) = match language {
        Language::Es => spanish(notice),
        Language::En => english(notice),
    };
    EmailMessage {
        to: to.to_string(),
        subject,
        body,
        attachments: Vec::new(),
        cc: Vec::new(),
        bcc: Vec::new(),
    }
}

fn english(notice: &Notice<'_>) -> (String, String) {
    match notice {
        Notice::VerifyEmail { code } => (
            "Facturador: verify your email".into(),
            format!(
                "Your verification code is {code}.\n\nIt expires in {CODE_TTL_MINUTES} minutes. If you did not request it, ignore this message.\n"
            ),
        ),
        Notice::MfaRecoveryCode { code } => (
            "Facturador: two-step verification recovery code".into(),
            format!(
                "Your recovery code is {code}.\n\nIt expires in {CODE_TTL_MINUTES} minutes. Using it turns off two-step verification on your account. If you did not request it, someone knows your password: change it now.\n"
            ),
        ),
        Notice::MfaDisableCode { code } => (
            "Facturador: code to turn off two-step verification".into(),
            format!(
                "Your code to turn off two-step verification is {code}.\n\nIt expires in {CODE_TTL_MINUTES} minutes. You also need your password to use it. If you did not request it, someone knows your password: change it now.\n"
            ),
        ),
        Notice::MfaEnabled => (
            "Facturador: two-step verification enabled".into(),
            "Two-step verification was enabled on your account.\n\nIf this was not you, change your password and contact your administrator.\n".into(),
        ),
        Notice::MfaDisabled => (
            "Facturador: two-step verification disabled".into(),
            "Two-step verification was disabled on your account.\n\nIf this was not you, change your password and contact your administrator.\n".into(),
        ),
        Notice::MfaRecoveryLogin => (
            "Facturador: sign-in with a recovery code".into(),
            "Someone signed in to your account using an email recovery code, which turned off two-step verification.\n\nSet it up again from your security settings. If this was not you, change your password now.\n".into(),
        ),
        Notice::AccountDeactivated => (
            "Facturador: your account was deactivated".into(),
            "An administrator deactivated your account. Your sessions were closed and you cannot sign in.\n\nContact your administrator if you think this is a mistake.\n".into(),
        ),
        Notice::AccountReactivated => (
            "Facturador: your account was reactivated".into(),
            "An administrator reactivated your account. You can sign in again.\n".into(),
        ),
        Notice::PasswordResetByAdmin => (
            "Facturador: an administrator changed your password".into(),
            "An administrator set a new password for your account and closed your sessions. You must choose a new password the next time you sign in.\n\nIf you did not expect this, contact your administrator.\n".into(),
        ),
        Notice::AdminGranted => (
            "Facturador: you are now an administrator".into(),
            "An administrator granted you administration permissions. You can switch between your account and Administration.\n".into(),
        ),
        Notice::AdminRevoked => (
            "Facturador: administration permissions removed".into(),
            "An administrator removed your administration permissions.\n".into(),
        ),
    }
}

fn spanish(notice: &Notice<'_>) -> (String, String) {
    match notice {
        Notice::VerifyEmail { code } => (
            "Facturador: verifica tu correo".into(),
            format!(
                "Tu código de verificación es {code}.\n\nExpira en {CODE_TTL_MINUTES} minutos. Si no lo solicitaste, ignora este mensaje.\n"
            ),
        ),
        Notice::MfaRecoveryCode { code } => (
            "Facturador: código de recuperación de la verificación en dos pasos".into(),
            format!(
                "Tu código de recuperación es {code}.\n\nExpira en {CODE_TTL_MINUTES} minutos. Al usarlo se desactiva la verificación en dos pasos de tu cuenta. Si no lo solicitaste, alguien conoce tu contraseña: cámbiala ahora.\n"
            ),
        ),
        Notice::MfaDisableCode { code } => (
            "Facturador: código para desactivar la verificación en dos pasos".into(),
            format!(
                "Tu código para desactivar la verificación en dos pasos es {code}.\n\nExpira en {CODE_TTL_MINUTES} minutos. También necesitas tu contraseña para usarlo. Si no lo solicitaste, alguien conoce tu contraseña: cámbiala ahora.\n"
            ),
        ),
        Notice::MfaEnabled => (
            "Facturador: verificación en dos pasos activada".into(),
            "Se activó la verificación en dos pasos en tu cuenta.\n\nSi no fuiste tú, cambia tu contraseña y contacta a tu administrador.\n".into(),
        ),
        Notice::MfaDisabled => (
            "Facturador: verificación en dos pasos desactivada".into(),
            "Se desactivó la verificación en dos pasos en tu cuenta.\n\nSi no fuiste tú, cambia tu contraseña y contacta a tu administrador.\n".into(),
        ),
        Notice::MfaRecoveryLogin => (
            "Facturador: inicio de sesión con código de recuperación".into(),
            "Alguien inició sesión en tu cuenta con un código de recuperación por correo, lo que desactivó la verificación en dos pasos.\n\nVuelve a configurarla desde la seguridad de tu cuenta. Si no fuiste tú, cambia tu contraseña ahora.\n".into(),
        ),
        Notice::AccountDeactivated => (
            "Facturador: tu cuenta fue desactivada".into(),
            "Un administrador desactivó tu cuenta. Se cerraron tus sesiones y no puedes iniciar sesión.\n\nContacta a tu administrador si crees que es un error.\n".into(),
        ),
        Notice::AccountReactivated => (
            "Facturador: tu cuenta fue reactivada".into(),
            "Un administrador reactivó tu cuenta. Ya puedes iniciar sesión de nuevo.\n".into(),
        ),
        Notice::PasswordResetByAdmin => (
            "Facturador: un administrador cambió tu contraseña".into(),
            "Un administrador estableció una nueva contraseña para tu cuenta y cerró tus sesiones. Deberás elegir una nueva contraseña la próxima vez que inicies sesión.\n\nSi no lo esperabas, contacta a tu administrador.\n".into(),
        ),
        Notice::AdminGranted => (
            "Facturador: ahora eres administrador".into(),
            "Un administrador te dio permisos de administración. Puedes alternar entre tu cuenta y Administración.\n".into(),
        ),
        Notice::AdminRevoked => (
            "Facturador: permisos de administración retirados".into(),
            "Un administrador retiró tus permisos de administración.\n".into(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_follow_the_account_language_and_carry_the_code() {
        let es = compose(
            "a@b.co",
            Language::Es,
            &Notice::VerifyEmail { code: "123456" },
        );
        let en = compose(
            "a@b.co",
            Language::En,
            &Notice::VerifyEmail { code: "123456" },
        );
        assert_eq!(es.to, "a@b.co");
        assert!(es.subject.contains("verifica") && es.body.contains("123456"));
        assert!(en.subject.contains("verify") && en.body.contains("123456"));
        let notices = [
            Notice::MfaRecoveryCode { code: "654321" },
            Notice::MfaDisableCode { code: "654321" },
            Notice::MfaEnabled,
            Notice::MfaDisabled,
            Notice::MfaRecoveryLogin,
            Notice::AccountDeactivated,
            Notice::AccountReactivated,
            Notice::PasswordResetByAdmin,
            Notice::AdminGranted,
            Notice::AdminRevoked,
        ];
        for notice in &notices {
            for language in Language::ALL {
                let message = compose("a@b.co", language, notice);
                assert!(!message.subject.is_empty() && !message.body.is_empty());
            }
        }
    }
}
