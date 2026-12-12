use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Semaphore;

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

impl Notice<'_> {
    /// What the notice is about, for logs: never the code it may carry.
    pub fn kind(&self) -> &'static str {
        match self {
            Notice::VerifyEmail { .. } => "verify_email",
            Notice::MfaRecoveryCode { .. } => "mfa_recovery_code",
            Notice::MfaDisableCode { .. } => "mfa_disable_code",
            Notice::MfaEnabled => "mfa_enabled",
            Notice::MfaDisabled => "mfa_disabled",
            Notice::MfaRecoveryLogin => "mfa_recovery_login",
            Notice::AccountDeactivated => "account_deactivated",
            Notice::AccountReactivated => "account_reactivated",
            Notice::PasswordResetByAdmin => "password_reset_by_admin",
            Notice::AdminGranted => "admin_granted",
            Notice::AdminRevoked => "admin_revoked",
        }
    }
}

/// Notices that may be in flight at once, per service.
pub const NOTIFICATION_SLOTS: usize = 32;
/// Notices that may wait for a free slot at once, per service. With the slots
/// this bounds the tasks a stuck mail host can pile up to 96 per service.
pub const NOTIFICATION_WAITING: usize = 64;
/// How long a notice waits for a free slot before it is dropped. Security
/// notices queue behind a busy mail host instead of vanishing at once, but the
/// wait is short next to the delivery deadline, so a long outage cannot grow a
/// backlog.
pub const NOTIFICATION_SLOT_WAIT: Duration = Duration::from_secs(10);
/// The longest one notice may take once it holds a slot, language lookup and
/// delivery together; past it the attempt is abandoned and the slot freed.
/// This is the only bound on a notice's delivery: the SMTP timeout covers
/// just the connection attempt, so a host that accepts and goes silent is cut
/// here (and, for the emails of a request, by the request's own bound).
pub const NOTIFICATION_DEADLINE: Duration = Duration::from_secs(60);

/// The limits of a [`Notifier`].
#[derive(Debug, Clone, Copy)]
pub struct NotifierLimits {
    /// Notices being delivered at once.
    pub slots: usize,
    /// Notices waiting for a slot at once; past it a notice is dropped.
    pub waiting: usize,
    /// How long a waiting notice waits for a slot.
    pub slot_wait: Duration,
    /// How long one notice may take once it holds a slot.
    pub deadline: Duration,
}

impl Default for NotifierLimits {
    fn default() -> Self {
        Self {
            slots: NOTIFICATION_SLOTS,
            waiting: NOTIFICATION_WAITING,
            slot_wait: NOTIFICATION_SLOT_WAIT,
            deadline: NOTIFICATION_DEADLINE,
        }
    }
}

/// Tells an account's owner about a change made by someone else, in the
/// account language, without making the request that caused it wait.
///
/// A notice is best effort by nature: nothing the caller answers depends on
/// it, so it is sent from a task of its own. A missing mailer, a failed or a
/// slow delivery never fails or delays the operation that caused the notice;
/// a failure is logged with the user id and the kind of notice, never with
/// the address or a code. When every slot is busy a notice waits for one, up
/// to `slot_wait`, in a queue of bounded length; only a notice that finds the
/// queue full, or whose wait runs out, is dropped, with a warning. A process
/// that shuts down does not wait for notices still in flight: they are
/// dropped with the runtime, as a notice the mail host never got would be.
///
/// The emails that ARE the answer to the user (the codes typed next) do not
/// come through here: they are sent inside the request and their failure is
/// the request's.
#[derive(Clone)]
pub struct Notifier {
    mailer: Arc<dyn Mailer>,
    settings: Arc<dyn SettingsRepository>,
    slots: Arc<Semaphore>,
    waiting: Arc<Semaphore>,
    limits: NotifierLimits,
}

impl Notifier {
    pub fn new(mailer: Arc<dyn Mailer>, settings: Arc<dyn SettingsRepository>) -> Self {
        Self::with_limits(mailer, settings, NotifierLimits::default())
    }

    pub fn with_limits(
        mailer: Arc<dyn Mailer>,
        settings: Arc<dyn SettingsRepository>,
        limits: NotifierLimits,
    ) -> Self {
        Self {
            mailer,
            settings,
            slots: Arc::new(Semaphore::new(limits.slots)),
            waiting: Arc::new(Semaphore::new(limits.waiting)),
            limits,
        }
    }

    /// Queues the notice and returns at once.
    pub fn notify(&self, user_id: i64, email: Option<&str>, notice: Notice<'static>) {
        let Some(email) = email else { return };
        if !self.mailer.available() {
            return;
        }
        let kind = notice.kind();
        let (slot, place) = match self.slots.clone().try_acquire_owned() {
            Ok(slot) => (Some(slot), None),
            Err(_) => match self.waiting.clone().try_acquire_owned() {
                Ok(place) => (None, Some(place)),
                Err(_) => {
                    tracing::warn!(
                        user_id,
                        notice = kind,
                        "account notification dropped: the waiting queue is full"
                    );
                    return;
                }
            },
        };
        let (mailer, settings, slots) = (
            self.mailer.clone(),
            self.settings.clone(),
            self.slots.clone(),
        );
        let limits = self.limits;
        let email = email.to_string();
        tokio::spawn(async move {
            let _slot = match slot {
                Some(slot) => slot,
                None => {
                    let waited =
                        tokio::time::timeout(limits.slot_wait, slots.acquire_owned()).await;
                    drop(place);
                    match waited {
                        Ok(Ok(slot)) => slot,
                        _ => {
                            tracing::warn!(
                                user_id,
                                notice = kind,
                                "account notification dropped: no free slot in time"
                            );
                            return;
                        }
                    }
                }
            };
            let delivery = async {
                let language = settings
                    .find(user_id)
                    .await
                    .ok()
                    .flatten()
                    .unwrap_or_default()
                    .locale;
                mailer.send(compose(&email, language, &notice)).await
            };
            match tokio::time::timeout(limits.deadline, delivery).await {
                Ok(Ok(())) => {}
                Ok(Err(failure)) => tracing::warn!(
                    user_id,
                    notice = kind,
                    code = %failure.code,
                    "account notification was not delivered"
                ),
                Err(_) => tracing::warn!(user_id, notice = kind, "account notification timed out"),
            }
        });
    }

    /// Waits until every notice queued so far has been delivered or given up.
    /// Production never needs it; tests use it to observe delivery.
    pub async fn settled(&self) {
        // Waiting notices first: each frees its place once it holds a slot.
        let waiting = self.waiting.acquire_many(self.limits.waiting as u32).await;
        let slots = self.slots.acquire_many(self.limits.slots as u32).await;
        drop((waiting, slots));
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
