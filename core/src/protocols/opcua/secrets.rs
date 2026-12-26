//! What the servers need to make a signed connection, and who may use them over the local
//! network. It is made when it is first needed, and stays in the folder of the user. No building
//! has any of it, so a building can be given to someone else.

use std::fs;
use std::io::{self, Write};
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::process;
use std::sync::{Mutex, PoisonError};

use opcua::crypto::{ApplicationCertificateKind, CertificateStore, X509Data, random};
use opcua::server::ANONYMOUS_USER_TOKEN_ID;
use serde::{Deserialize, Serialize};

/// What the servers call themselves. The certificate has it too, and a client compares them.
pub const APPLICATION_URI: &str = "urn:building-simulator:devices";

/// The files in the folder of the certificate.
const CERTIFICATE: &str = "certificate.der";
const PRIVATE_KEY: &str = "private-key.pem";

/// Clients trust a certificate by hand, so it must not end while anyone uses the simulator.
const DAYS: u32 = 20 * 365;

/// The user that is made at first.
const FIRST_USER: &str = "operator";

/// The secrets of all servers of one run.
#[derive(Debug)]
pub struct Secrets {
    /// `None` when the computer has no folder for the user.
    folder: Option<PathBuf>,
    /// Only one server at a time may look for the files, and make them.
    making: Mutex<()>,
}

/// Where the certificate and its key are.
#[derive(Clone, Debug)]
pub struct Certificate {
    pub certificate: PathBuf,
    pub private_key: PathBuf,
}

/// Who may connect from another computer.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct User {
    pub name: String,
    pub password: String,
}

impl Secrets {
    pub fn new(folder: Option<PathBuf>) -> Self {
        Self {
            folder,
            making: Mutex::new(()),
        }
    }

    /// Where the certificates of clients go.
    pub fn clients(&self) -> Option<PathBuf> {
        Some(self.folder.as_ref()?.join("clients"))
    }

    /// The certificate of the servers at `address`. Making it can take seconds.
    ///
    /// A client compares the address with those in the certificate. One card can get another
    /// address each day, so the one for this computer does not have them: whoever trusts it does
    /// not have to do so again.
    ///
    /// # Errors
    /// Why there is none, in words for people.
    pub fn certificate(&self, address: Ipv4Addr) -> Result<Certificate, String> {
        let folder = self.folder()?;
        let _alone = self.making.lock().unwrap_or_else(PoisonError::into_inner);
        let name = if address == Ipv4Addr::LOCALHOST {
            "server".to_owned()
        } else {
            format!("server-{address}")
        };
        let own = folder.join(&name);
        let of = |folder: &Path| Certificate {
            certificate: folder.join(CERTIFICATE),
            private_key: folder.join(PRIVATE_KEY),
        };
        if !own.exists() {
            let make = || -> Result<(), String> {
                let told = |error: io::Error| error.to_string();
                // First beside it. Another building can start at the same time, and must not
                // find half of it.
                let new = folder.join(format!("{name}.{}.new", process::id()));
                fs::create_dir_all(&new).map_err(told)?;
                let made = make_certificate(&of(&new), address).and_then(|()| {
                    // It fails when the other building was faster. Its certificate is as good.
                    let moved = fs::rename(&new, &own);
                    moved.or_else(|error| {
                        if own.exists() {
                            Ok(())
                        } else {
                            Err(told(error))
                        }
                    })
                });
                if new.exists() {
                    let _ = fs::remove_dir_all(&new);
                }
                made
            };
            make().map_err(|error| {
                format!("cannot make a certificate in {}: {error}", own.display())
            })?;
        }
        let files = of(&own);
        for it in [&files.certificate, &files.private_key] {
            fs::File::open(it).map_err(|error| format!("cannot read {}: {error}", it.display()))?;
        }
        Ok(files)
    }

    /// Who may connect from another computer. A person can change the file.
    ///
    /// # Errors
    /// Why nobody can, in words for people.
    pub fn user(&self) -> Result<User, String> {
        let folder = self.folder()?;
        let _alone = self.making.lock().unwrap_or_else(PoisonError::into_inner);
        let file = folder.join("user.json");
        if !file.exists() {
            fs::create_dir_all(folder)
                .and_then(|()| make_user(&file))
                .map_err(|error| format!("cannot write {}: {error}", file.display()))?;
        }
        let read = fs::read(&file).map_err(|error| error.to_string());
        let user: Result<User, _> =
            read.and_then(|it| serde_json::from_slice(&it).map_err(|error| error.to_string()));
        let user = user.map_err(|error| format!("cannot read {}: {error}", file.display()))?;
        if user.name.trim().is_empty() || user.password.is_empty() {
            return Err(format!("{} has no name or no password", file.display()));
        }
        // The library would let anyone in under this name.
        if user.name == ANONYMOUS_USER_TOKEN_ID {
            return Err(format!("{} has a name that is not allowed", file.display()));
        }
        Ok(user)
    }

    fn folder(&self) -> Result<&Path, String> {
        let folder = self.folder.as_deref();
        folder.ok_or_else(|| "this computer has no folder for your settings".to_owned())
    }
}

fn make_certificate(files: &Certificate, address: Ipv4Addr) -> Result<(), String> {
    let addresses = vec![address.to_string()];
    // With the names of this computer.
    let names = X509Data::alt_host_names(APPLICATION_URI, Some(addresses), true, true, false);
    let about = X509Data {
        key_size: 2048,
        common_name: "Building Simulator".to_owned(),
        organization: "Building Simulator".to_owned(),
        organizational_unit: "Simulated devices".to_owned(),
        country: "SE".to_owned(),
        state: "None".to_owned(),
        alt_host_names: names,
        certificate_duration_days: DAYS,
    };
    let kind = ApplicationCertificateKind::RSA;
    let Certificate {
        certificate,
        private_key,
    } = files;
    // Only the user can read the key.
    CertificateStore::create_certificate_and_key(kind, &about, true, certificate, private_key)?;
    Ok(())
}

/// Makes the first user, with a password that nobody can guess.
fn make_user(file: &Path) -> io::Result<()> {
    let mut password = [0; 12];
    random::bytes(&mut password);
    let user = User {
        name: FIRST_USER.to_owned(),
        password: password.iter().map(|it| format!("{it:02x}")).collect(),
    };
    match write_secret(file, &serde_json::to_vec_pretty(&user)?) {
        // Another building was faster.
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        written => written,
    }
}

/// Writes a new file that only this user can read. On Windows, others cannot read what is in the
/// folder of a user anyway.
fn write_secret(file: &Path, content: &[u8]) -> io::Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(file)?.write_all(content)
}

#[cfg(test)]
mod tests {
    use opcua::crypto::X509;

    use super::*;

    #[test]
    fn a_certificate_and_a_user_are_made_once() {
        let folder = tempfile::tempdir().expect("a folder");
        let secrets = || Secrets::new(Some(folder.path().join("opcua")));
        let made = secrets()
            .certificate(Ipv4Addr::LOCALHOST)
            .expect("a certificate");
        let first = fs::read(&made.certificate).expect("a file");
        let again = secrets()
            .certificate(Ipv4Addr::LOCALHOST)
            .expect("the same");
        assert_eq!(fs::read(&again.certificate).expect("a file"), first);
        let certificate = X509::from_der(&first).expect("a certificate");
        assert!(
            certificate
                .is_application_uri_valid(APPLICATION_URI)
                .is_ok()
        );
        assert!(certificate.is_hostname_valid("127.0.0.1").is_ok());
        let there = Ipv4Addr::new(192, 0, 2, 1);
        let other = secrets().certificate(there).expect("a certificate");
        let other = X509::from_der(&fs::read(&other.certificate).expect("a file"));
        let other = other.expect("a certificate");
        assert!(other.is_hostname_valid("192.0.2.1").is_ok());

        let user = secrets().user().expect("a user");
        assert_eq!((user.name.as_str(), user.password.len()), (FIRST_USER, 24));
        assert_eq!(secrets().user().expect("the same").password, user.password);
        // Nothing else is left behind.
        let files = fs::read_dir(folder.path().join("opcua")).expect("a folder");
        assert_eq!(files.count(), 3);
    }

    #[test]
    fn nobody_gets_in_with_a_file_that_is_wrong() {
        let folder = tempfile::tempdir().expect("a folder");
        let secrets = Secrets::new(Some(folder.path().to_owned()));
        for wrong in [
            "",
            r#"{"name":"operator","password":""}"#,
            r#"{"name":"ANONYMOUS","password":"a"}"#,
        ] {
            fs::write(folder.path().join("user.json"), wrong).expect("a file");
            assert!(secrets.user().is_err(), "{wrong}");
        }
        assert!(Secrets::new(None).certificate(Ipv4Addr::LOCALHOST).is_err());
    }
}
