//! The certificate of the BMS, and those of the devices that it trusts.
//!
//! OPC UA signs what it sends. Each side has a certificate, which says who it is, and must be
//! told once that the other one is right. The BMS trusts exactly the certificates that a person
//! has said yes to, and those in the files that it was given at its start. A device that gets
//! another certificate is a stranger again.
//!
//! All of it is in the folder of the user, and never in a project.

use std::collections::BTreeMap;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process;
use std::sync::{Mutex, MutexGuard, PoisonError};

use opcua::crypto::{ApplicationCertificateKind, CertificateStore, PrivateKey, X509, X509Data};
use schemars::JsonSchema;
use serde::Serialize;
use tokio::sync::OnceCell;
use tokio::task;

/// The environment variable that names another folder than the user's own. Tests use it.
pub const FOLDER_VARIABLE: &str = "BSIM_USER_FOLDER";

/// What the BMS calls itself. Its certificate has it too, and a device can compare them.
pub(super) const APPLICATION_URI: &str = "urn:building-simulator:bms";

/// Devices trust the BMS by hand, so its certificate must not end while anyone uses it.
const DAYS: u32 = 20 * 365;

const OWN: &str = "own";
const CERTIFICATE: &str = "certificate.der";
const PRIVATE_KEY: &str = "private-key.pem";
const TRUSTED: &str = "trusted";

const KIND: ApplicationCertificateKind = ApplicationCertificateKind::RSA;

/// Who the BMS is, and whom it trusts.
pub struct Security {
    /// `None` when the computer has no folder for the user.
    folder: Option<PathBuf>,
    /// Files with a certificate. They may be made after the start.
    given: Vec<PathBuf>,
    own: OnceCell<Own>,
    /// The certificates that nobody has said yes to, by their fingerprints.
    strangers: Mutex<BTreeMap<String, X509>>,
}

pub(super) type Own = (X509, PrivateKey);

/// What a person can compare before trusting a device.
#[derive(Clone, Debug, Eq, JsonSchema, PartialEq, Serialize)]
pub struct Certificate {
    /// The SHA-256 digest, in 64 hexadecimal digits. No other certificate has the same.
    pub fingerprint: String,
    /// Whom it is for, in its own words.
    pub name: String,
    /// In milliseconds since 1970.
    pub valid_from_ms: i64,
    pub valid_until_ms: i64,
}

impl Security {
    /// In the folder of the user. The certificates in the files `given` are trusted too.
    pub fn of_user(given: Vec<PathBuf>) -> Self {
        let folder = user_folder().map(|it| it.join("bms").join("opcua"));
        Self::new(folder, given)
    }

    /// In this `folder`, which does not have to be there yet.
    pub fn new(folder: Option<PathBuf>, given: Vec<PathBuf>) -> Self {
        Self {
            folder,
            given,
            own: OnceCell::new(),
            strangers: Mutex::default(),
        }
    }

    /// Makes the certificate of the BMS when it has none yet, which can take seconds. Without
    /// this, the first reading has to wait for it, and a simulated building with it.
    pub async fn prepare(&self) {
        // Whoever needs it is told why there is none.
        let _ = self.own().await;
    }

    /// The certificate of the BMS and its key. It is made when it is first needed, which can take
    /// seconds.
    ///
    /// # Errors
    /// Why there is none, in words for people.
    pub(super) async fn own(&self) -> Result<&Own, String> {
        let folder = self.folder.clone();
        let read = || async {
            let folder = folder.ok_or("this computer has no folder for your settings")?;
            let read = task::spawn_blocking(move || own_in(&folder)).await;
            read.map_err(|error| error.to_string())?
        };
        self.own.get_or_try_init(read).await
    }

    /// Whether someone has said yes to it.
    pub(super) fn trusts(&self, certificate: &X509) -> bool {
        let same = |file: &Path| {
            let known = CertificateStore::read_cert(file);
            known.is_ok_and(|it| it.sha256_fingerprint() == certificate.sha256_fingerprint())
        };
        let trusted = self.trusted(&fingerprint(certificate));
        self.given.iter().any(|it| same(it)) || trusted.is_some_and(|it| same(&it))
    }

    /// Remembers it, so that a person can say yes to it.
    pub(super) fn ask_about(&self, certificate: &X509) -> Certificate {
        let about = Certificate::new(certificate);
        let mut strangers = self.strangers();
        strangers.insert(about.fingerprint.clone(), certificate.clone());
        about
    }

    /// Trusts a certificate from now on, also after the next start.
    ///
    /// # Errors
    /// If no device has shown it, or it cannot be stored.
    pub fn trust(&self, fingerprint: &str) -> Result<(), String> {
        let certificate = self.strangers().get(fingerprint).cloned();
        let certificate = certificate.ok_or("no device has shown a certificate like that")?;
        let file = self.trusted(fingerprint);
        let file = file.ok_or("this computer has no folder for your settings")?;
        let store = || -> io::Result<()> {
            let encoded = certificate.to_der().map_err(io::Error::other)?;
            file.parent().map_or(Ok(()), fs::create_dir_all)?;
            // Nobody may ever see half a file.
            let new = file.with_extension(format!("{}.new", process::id()));
            fs::write(&new, encoded)?;
            fs::rename(&new, &file)
        };
        store().map_err(|error| format!("cannot write {}: {error}", file.display()))?;
        self.strangers().remove(fingerprint);
        Ok(())
    }

    /// Where it is when it is trusted.
    fn trusted(&self, fingerprint: &str) -> Option<PathBuf> {
        let folder = self.folder.as_ref()?.join(TRUSTED);
        Some(folder.join(format!("{fingerprint}.der")))
    }

    fn strangers(&self) -> MutexGuard<'_, BTreeMap<String, X509>> {
        self.strangers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

impl Certificate {
    fn new(certificate: &X509) -> Self {
        // The library gives the type of the name too.
        let name = certificate.common_name().ok();
        let name = name.map(|it| it.trim_start_matches("CN=").to_owned());
        let (from, until) = (certificate.not_before(), certificate.not_after());
        Self {
            fingerprint: fingerprint(certificate),
            name: name.unwrap_or_else(|| certificate.subject_name()),
            valid_from_ms: from.map_or(0, |it| it.timestamp_millis()),
            valid_until_ms: until.map_or(0, |it| it.timestamp_millis()),
        }
    }
}

fn fingerprint(certificate: &X509) -> String {
    let digest = certificate.sha256_fingerprint();
    digest.iter().map(|it| format!("{it:02x}")).collect()
}

/// Reads the certificate and the key in `folder`, or makes them.
fn own_in(folder: &Path) -> Result<Own, String> {
    static ALONE: Mutex<()> = Mutex::new(());
    let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
    let own = folder.join(OWN);
    if !own.exists() {
        make_own(folder, &own)
            .map_err(|error| format!("cannot make a certificate in {}: {error}", own.display()))?;
    }
    let certificate = CertificateStore::read_cert(&own.join(CERTIFICATE))?;
    let private_key = CertificateStore::read_pkey(&own.join(PRIVATE_KEY))?;
    Ok((certificate, private_key))
}

fn make_own(folder: &Path, own: &Path) -> Result<(), String> {
    let told = |error: io::Error| error.to_string();
    let names = X509Data::alt_host_names(APPLICATION_URI, None, true, true, false);
    let about = X509Data {
        key_size: 2048,
        common_name: "Building Simulator BMS".to_owned(),
        organization: "Building Simulator".to_owned(),
        organizational_unit: "BMS".to_owned(),
        country: "SE".to_owned(),
        state: "None".to_owned(),
        alt_host_names: names,
        certificate_duration_days: DAYS,
    };
    // First beside it. Another BMS can start at the same time, and must not find half of it.
    let new = folder.join(format!("{OWN}.{}.new", process::id()));
    fs::create_dir_all(&new).map_err(told)?;
    let (certificate, private_key) = (new.join(CERTIFICATE), new.join(PRIVATE_KEY));
    // Only the user can read the key.
    let made = CertificateStore::create_certificate_and_key(
        KIND,
        &about,
        true,
        &certificate,
        &private_key,
    );
    let made = made.and_then(|_| match fs::rename(&new, own) {
        // The other BMS was faster. Its certificate is as good.
        Err(error) if !own.exists() => Err(told(error)),
        _ => Ok(()),
    });
    if new.exists() {
        let _ = fs::remove_dir_all(&new);
    }
    made
}

/// Where programs keep the settings of a user on this system. The core has the same folder.
fn user_folder() -> Option<PathBuf> {
    let variable = |name| env::var_os(name).filter(|it: &OsString| !it.is_empty());
    if let Some(folder) = variable(FOLDER_VARIABLE) {
        return Some(folder.into());
    }
    let folder = if cfg!(windows) {
        PathBuf::from(variable("APPDATA")?)
    } else if cfg!(target_os = "macos") {
        PathBuf::from(variable("HOME")?).join("Library/Application Support")
    } else {
        variable("XDG_CONFIG_HOME").map_or_else(
            || Some(PathBuf::from(variable("HOME")?).join(".config")),
            |it| Some(it.into()),
        )?
    };
    Some(folder.join("Building Simulator"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn the_certificate_is_made_once_and_trust_stays() {
        let folder = tempfile::tempdir().expect("a folder");
        let security = || Security::new(Some(folder.path().join("opcua")), Vec::new());
        let first = security();
        let (own, _) = first.own().await.expect("a certificate");
        let again = security();
        let (same, _) = again.own().await.expect("the same");
        assert_eq!(fingerprint(own), fingerprint(same));
        assert!(own.is_application_uri_valid(APPLICATION_URI).is_ok());

        // Any certificate will do as that of a device.
        assert!(!first.trusts(own));
        assert!(first.trust(&fingerprint(own)).is_err(), "nobody showed it");
        let about = first.ask_about(own);
        assert_eq!(about.name, "Building Simulator BMS");
        assert_eq!(about.fingerprint.len(), 64);
        assert!(about.valid_from_ms < about.valid_until_ms);
        assert!(!first.trusts(own), "asking is not enough");
        first.trust(&about.fingerprint).expect("it is there");
        assert!(first.trusts(own));
        assert!(security().trusts(own), "also after the next start");
    }

    #[tokio::test]
    async fn a_certificate_that_was_given_is_trusted_when_its_file_comes() {
        let folder = tempfile::tempdir().expect("a folder");
        let other = Security::new(Some(folder.path().join("other")), Vec::new());
        let file = folder.path().join("other").join(OWN).join(CERTIFICATE);
        let security = Security::new(None, vec![file]);
        let (theirs, _) = other.own().await.expect("a certificate");
        assert!(security.trusts(theirs));
        assert!(security.own().await.is_err(), "there is no folder");
    }
}
