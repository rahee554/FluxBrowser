//! Browser cookie as exchanged with CDP (`Network.Cookie`); used by encrypted session backup.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Cookie {
    pub name: String,
    pub value: String,
    pub domain: String,
    pub path: String,
    pub expires: Option<f64>,
    pub http_only: bool,
    pub secure: bool,
    pub same_site: Option<String>,
}

impl Cookie {
    /// From a CDP `Network.Cookie` (expires -1 / session = null).
    pub fn from_cdp(c: &Value) -> Cookie {
        Cookie {
            name: c["name"].as_str().unwrap_or("").into(),
            value: c["value"].as_str().unwrap_or("").into(),
            domain: c["domain"].as_str().unwrap_or("").into(),
            path: c["path"].as_str().unwrap_or("/").into(),
            expires: c["expires"].as_f64().filter(|e| *e > 0.0),
            http_only: c["httpOnly"].as_bool().unwrap_or(false),
            secure: c["secure"].as_bool().unwrap_or(false),
            same_site: c["sameSite"].as_str().map(String::from),
        }
    }

    pub fn to_cdp(&self) -> Value {
        let mut v = json!({"name": self.name, "value": self.value, "domain": self.domain, "path": self.path,
            "httpOnly": self.http_only, "secure": self.secure});
        if let Some(e) = self.expires {
            v["expires"] = json!(e);
        }
        if let Some(s) = &self.same_site {
            v["sameSite"] = json!(s);
        }
        v
    }
}
