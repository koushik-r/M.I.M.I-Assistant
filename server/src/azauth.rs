//! Microsoft Entra access token for Azure DevOps via the Azure CLI (`az login` once; no PAT).
//! Held in memory only; never written to disk or logs.
use anyhow::{anyhow, bail, Result};
use std::process::Command;
use std::sync::Mutex;
use std::time::Duration;

const ADO_RESOURCE: &str = "499b84ac-1321-427f-aa17-267ca6975798";
static CACHE: Mutex<Option<(String, f64)>> = Mutex::new(None);

pub fn az_token() -> Result<String> {
    let now = crate::util::epoch_secs();
    if let Some((t, exp)) = CACHE.lock().unwrap().as_ref() {
        if now < exp - 300.0 {
            return Ok(t.clone());
        }
    }
    let exe = which::which("az").map_err(|_| anyhow!("auth is 'az' but the Azure CLI (az) is not installed or not on PATH"))?;
    let mut cmd = Command::new(exe);
    cmd.args(["account", "get-access-token", "--resource", ADO_RESOURCE, "--output", "json"]);
    let (code, out, err) = crate::util::run_capture(&mut cmd, Duration::from_secs(60))
        .map_err(|e| anyhow!("could not run az: {e}"))?;
    if code != 0 {
        let last = err.trim().lines().last().map(|l| crate::util::head_chars(l, 160));
        bail!("az could not get a token; run `az login`{}", last.map(|l| format!(" ({l})")).unwrap_or_default());
    }
    let d: serde_json::Value = serde_json::from_str(&out).map_err(|_| anyhow!("az returned an unreadable token response"))?;
    let token = d.get("accessToken").and_then(|t| t.as_str()).ok_or_else(|| anyhow!("az returned an unreadable token response"))?.to_string();
    let exp = d.get("expires_on").and_then(|e| e.as_f64().or_else(|| e.as_str().and_then(|s| s.parse().ok())));
    *CACHE.lock().unwrap() = Some((token.clone(), exp.unwrap_or(now + 1800.0)));
    Ok(token)
}
