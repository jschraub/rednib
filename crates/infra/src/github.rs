use reqwest::{blocking::Client, redirect::Policy};
use serde::Deserialize;
use std::{process::Command, time::Duration};

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Failure {
    MissingTool,
    Credentials,
    Mismatch,
    Rejected,
    Offline,
    Denied,
    Limited,
    Invalid,
}
impl Failure {
    pub fn advice(self) -> &'static str {
        match self {
            Self::MissingTool => {
                "Missing gh. Install GitHub CLI or configure another credential source."
            }
            Self::Credentials => "No credentials. Check gh auth status for github.com.",
            Self::Mismatch => "Wrong GitHub account. Check the requested login.",
            Self::Rejected => "Expired or rejected credentials. Renew your sign-in.",
            Self::Offline => "GitHub unavailable. Check connectivity and retry.",
            Self::Denied => "Access denied. Check repository permissions.",
            Self::Limited => "GitHub rate limit. Retry later.",
            Self::Invalid => "Unexpected GitHub response. Check the request and retry.",
        }
    }
}

pub fn name(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 100
        && !matches!(value, "." | "..")
        && !value.starts_with('-')
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

#[derive(Deserialize)]
pub struct Account {
    pub login: String,
    pub id: u64,
}

struct Transport {
    client: Client,
    base: String,
    token: String,
}
impl Transport {
    fn get(&self, path: &str) -> Result<reqwest::blocking::Response, Failure> {
        let response = self
            .client
            .get(format!("{}{path}", self.base))
            .bearer_auth(&self.token)
            .send()
            .map_err(|_| Failure::Offline)?;
        match response.status().as_u16() {
            200 => Ok(response),
            401 => Err(Failure::Rejected),
            403 if response
                .headers()
                .get("x-ratelimit-remaining")
                .is_some_and(|v| v == "0") =>
            {
                Err(Failure::Limited)
            }
            429 => Err(Failure::Limited),
            403 | 404 => Err(Failure::Denied),
            500..=599 => Err(Failure::Offline),
            _ => Err(Failure::Invalid),
        }
    }
}
pub struct Github {
    pub account: Account,
    transport: Transport,
}
impl Github {
    pub fn connect(login: &str) -> Result<Self, Failure> {
        Self::verify(login, Command::new("gh"), "https://api.github.com")
    }
    fn verify(login: &str, mut gh: Command, base: &str) -> Result<Self, Failure> {
        if !name(login) {
            return Err(Failure::Mismatch);
        }
        let out = gh
            .args(["auth", "token", "--hostname", "github.com", "--user", login])
            .env("GH_PROMPT_DISABLED", "1")
            .output()
            .map_err(|_| Failure::MissingTool)?;
        let token = String::from_utf8(out.stdout)
            .map_err(|_| Failure::Credentials)?
            .trim()
            .to_owned();
        if !out.status.success() || token.is_empty() {
            return Err(Failure::Credentials);
        }
        let client = Client::builder()
            .user_agent("rednib")
            .timeout(Duration::from_secs(15))
            .redirect(Policy::none())
            .build()
            .map_err(|_| Failure::Offline)?;
        let transport = Transport {
            client,
            base: base.into(),
            token,
        };
        let account: Account = transport
            .get("/user")?
            .json()
            .map_err(|_| Failure::Invalid)?;
        if !account.login.eq_ignore_ascii_case(login) {
            return Err(Failure::Mismatch);
        }
        Ok(Self { account, transport })
    }
    pub fn connected(&self) -> bool {
        !self.transport.token.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::TcpListener,
        thread,
    };
    fn fake(login: &str, replies: Vec<&'static str>) -> Result<Github, Failure> {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        thread::spawn(move || {
            for body in replies {
                let (mut socket, _) = listener.accept().unwrap();
                let mut request = [0; 4096];
                let n = socket.read(&mut request).unwrap();
                assert!(String::from_utf8_lossy(&request[..n]).starts_with("GET /"));
                write!(
                    socket,
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
            }
        });
        let home = tempfile::tempdir().unwrap();
        let mut gh = Command::new("/bin/sh");
        gh.env_clear().env("HOME", home.path()).args([
            "-c",
            "test \"$1\" = auth && test \"$2\" = token && echo synthetic-secret",
            "gh",
        ]);
        Github::verify(login, gh, &url)
    }
    const WHO: &str = r#"{"id":7,"login":"sam"}"#;
    #[test]
    fn verifies_before_exposing_client() {
        assert_eq!(fake("SAM", vec![WHO]).unwrap().account.id, 7);
        let error = fake("other", vec![WHO]).err().unwrap();
        assert_eq!(error, Failure::Mismatch);
        assert!(!error.advice().contains("synthetic-secret"));
    }
}
