//! Minimal Cloudflare API v4 client for named-tunnel setup (ADR-008).
//!
//! Endpoints (checked against the Cloudflare OpenAPI schema,
//! <https://developers.cloudflare.com/api/> and
//! <https://github.com/cloudflare/api-schemas>):
//! - List zones: `GET /zones`
//!   <https://developers.cloudflare.com/api/resources/zones/methods/list/>
//! - Create tunnel: `POST /accounts/{account_id}/cfd_tunnel` (`name`, `config_src: "cloudflare"`)
//!   <https://developers.cloudflare.com/api/resources/zero_trust/subresources/tunnels/subresources/cloudflared/methods/create/>
//! - Ingress config: `PUT /accounts/{account_id}/cfd_tunnel/{tunnel_id}/configurations`
//!   <https://developers.cloudflare.com/api/resources/zero_trust/subresources/tunnels/subresources/cloudflared/subresources/configurations/methods/update/>
//! - Tunnel token: `GET /accounts/{account_id}/cfd_tunnel/{tunnel_id}/token` (result is a string)
//!   <https://developers.cloudflare.com/api/resources/zero_trust/subresources/tunnels/subresources/cloudflared/subresources/token/methods/get/>
//! - DNS: `POST /zones/{zone_id}/dns_records`, `DELETE /zones/{zone_id}/dns_records/{id}`
//!   <https://developers.cloudflare.com/api/resources/dns/subresources/records/methods/create/>
//! - Teardown: `DELETE …/cfd_tunnel/{tunnel_id}/connections`, `DELETE …/cfd_tunnel/{tunnel_id}`
//!   <https://developers.cloudflare.com/api/resources/zero_trust/subresources/tunnels/subresources/cloudflared/methods/delete/>
//!
//! Required token permissions: Account › Cloudflare Tunnel › Edit, Zone › DNS
//! › Edit (one zone), Zone › Zone › Read (zone picker).

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Production API base.
pub const API_BASE: &str = "https://api.cloudflare.com/client/v4";

#[derive(Debug, thiserror::Error)]
pub enum CfError {
    #[error("cannot reach the Cloudflare API: {0}")]
    Transport(String),
    #[error("Cloudflare API error ({status}): {message}")]
    Api { status: u16, message: String },
    #[error("unexpected Cloudflare API response: {0}")]
    Shape(String),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Zone {
    pub id: String,
    pub name: String,
    pub account_id: String,
    pub account_name: String,
}

/// What [`Client::setup_named`] created (ids needed for teardown).
#[derive(Debug, Clone, PartialEq)]
pub struct Created {
    pub tunnel_id: String,
    pub dns_record_id: String,
    pub tunnel_token: String,
}

pub struct Client {
    base: String,
    token: String,
    http: reqwest::Client,
}

impl Client {
    pub fn new(base: &str, token: &str) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .user_agent(format!("9aihub/{}", env!("CARGO_PKG_VERSION")))
            .build()
            .unwrap_or_default();
        Self {
            base: base.trim_end_matches('/').to_string(),
            token: token.trim().to_string(),
            http,
        }
    }

    async fn call(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<Value>,
    ) -> Result<Value, CfError> {
        let mut rb = self
            .http
            .request(method, format!("{}{path}", self.base))
            .bearer_auth(&self.token);
        if let Some(b) = body {
            rb = rb.json(&b);
        }
        let resp = rb
            .send()
            .await
            .map_err(|e| CfError::Transport(e.without_url().to_string()))?;
        let status = resp.status().as_u16();
        let v: Value = resp.json().await.unwrap_or(Value::Null);
        let success = v.get("success").and_then(Value::as_bool).unwrap_or(false);
        if !(200..300).contains(&status) || !success {
            let message = v["errors"]
                .as_array()
                .map(|errs| {
                    errs.iter()
                        .map(|e| {
                            format!(
                                "{} ({})",
                                e["message"].as_str().unwrap_or("error"),
                                e["code"].as_i64().unwrap_or(0)
                            )
                        })
                        .collect::<Vec<_>>()
                        .join("; ")
                })
                .filter(|m| !m.is_empty())
                .unwrap_or_else(|| "request failed".into());
            return Err(CfError::Api {
                status,
                message: crate::util::scrub(&message),
            });
        }
        Ok(v.get("result").cloned().unwrap_or(Value::Null))
    }

    /// Zones the token can see (first 50, active ones).
    pub async fn zones(&self) -> Result<Vec<Zone>, CfError> {
        let v = self
            .call(
                reqwest::Method::GET,
                "/zones?per_page=50&status=active",
                None,
            )
            .await?;
        let arr = v.as_array().ok_or_else(|| CfError::Shape("zones".into()))?;
        Ok(arr
            .iter()
            .filter_map(|z| {
                Some(Zone {
                    id: z["id"].as_str()?.to_string(),
                    name: z["name"].as_str()?.to_string(),
                    account_id: z["account"]["id"].as_str()?.to_string(),
                    account_name: z["account"]["name"].as_str().unwrap_or("").to_string(),
                })
            })
            .collect())
    }

    pub async fn create_tunnel(&self, account_id: &str, name: &str) -> Result<String, CfError> {
        let v = self
            .call(
                reqwest::Method::POST,
                &format!("/accounts/{account_id}/cfd_tunnel"),
                Some(json!({ "name": name, "config_src": "cloudflare" })),
            )
            .await?;
        v["id"]
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| CfError::Shape("tunnel id".into()))
    }

    /// Ingress: `hostname` → `service`, everything else 404.
    pub async fn put_ingress(
        &self,
        account_id: &str,
        tunnel_id: &str,
        hostname: &str,
        service: &str,
    ) -> Result<(), CfError> {
        self.call(
            reqwest::Method::PUT,
            &format!("/accounts/{account_id}/cfd_tunnel/{tunnel_id}/configurations"),
            Some(json!({
                "config": {
                    "ingress": [
                        { "hostname": hostname, "service": service, "originRequest": {} },
                        { "service": "http_status:404" }
                    ]
                }
            })),
        )
        .await
        .map(|_| ())
    }

    /// Proxied CNAME `hostname` → `<tunnel_id>.cfargotunnel.com`. Returns the record id.
    pub async fn create_cname(
        &self,
        zone_id: &str,
        hostname: &str,
        tunnel_id: &str,
    ) -> Result<String, CfError> {
        let v = self
            .call(
                reqwest::Method::POST,
                &format!("/zones/{zone_id}/dns_records"),
                Some(json!({
                    "type": "CNAME",
                    "name": hostname,
                    "content": format!("{tunnel_id}.cfargotunnel.com"),
                    "proxied": true,
                    "ttl": 1,
                    "comment": "9AIHub public access (managed by 9AIHub)"
                })),
            )
            .await?;
        v["id"]
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| CfError::Shape("dns record id".into()))
    }

    pub async fn tunnel_token(&self, account_id: &str, tunnel_id: &str) -> Result<String, CfError> {
        let v = self
            .call(
                reqwest::Method::GET,
                &format!("/accounts/{account_id}/cfd_tunnel/{tunnel_id}/token"),
                None,
            )
            .await?;
        v.as_str()
            .map(str::to_string)
            .ok_or_else(|| CfError::Shape("tunnel token".into()))
    }

    pub async fn delete_dns(&self, zone_id: &str, record_id: &str) -> Result<(), CfError> {
        self.call(
            reqwest::Method::DELETE,
            &format!("/zones/{zone_id}/dns_records/{record_id}"),
            None,
        )
        .await
        .map(|_| ())
    }

    pub async fn delete_tunnel(&self, account_id: &str, tunnel_id: &str) -> Result<(), CfError> {
        // Stale connections block deletion; clean them first (best effort).
        let _ = self
            .call(
                reqwest::Method::DELETE,
                &format!("/accounts/{account_id}/cfd_tunnel/{tunnel_id}/connections"),
                None,
            )
            .await;
        self.call(
            reqwest::Method::DELETE,
            &format!("/accounts/{account_id}/cfd_tunnel/{tunnel_id}"),
            None,
        )
        .await
        .map(|_| ())
    }

    /// Tunnel + ingress + DNS + token. On a failure after the tunnel exists,
    /// what was created is removed again.
    pub async fn setup_named(
        &self,
        zone: &Zone,
        hostname: &str,
        service: &str,
    ) -> Result<Created, CfError> {
        let name = format!(
            "9aihub-{}-{}",
            hostname.replace('.', "-"),
            &uuid::Uuid::new_v4().simple().to_string()[..6]
        );
        let tunnel_id = self.create_tunnel(&zone.account_id, &name).await?;
        let rest = async {
            self.put_ingress(&zone.account_id, &tunnel_id, hostname, service)
                .await?;
            let dns = self.create_cname(&zone.id, hostname, &tunnel_id).await?;
            match self.tunnel_token(&zone.account_id, &tunnel_id).await {
                Ok(t) => Ok((dns, t)),
                Err(e) => {
                    let _ = self.delete_dns(&zone.id, &dns).await;
                    Err(e)
                }
            }
        }
        .await;
        match rest {
            Ok((dns_record_id, tunnel_token)) => Ok(Created {
                tunnel_id,
                dns_record_id,
                tunnel_token,
            }),
            Err(e) => {
                let _ = self.delete_tunnel(&zone.account_id, &tunnel_id).await;
                Err(e)
            }
        }
    }
}

/// `sub` + `.` + `zone` (sub may be empty = apex), validated as DNS labels.
pub fn fqdn(sub: &str, zone: &str) -> Result<String, String> {
    let sub = sub.trim().trim_end_matches('.').to_ascii_lowercase();
    let zone = zone.trim().trim_end_matches('.').to_ascii_lowercase();
    let ok_label = |l: &str| {
        !l.is_empty()
            && l.len() <= 63
            && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
            && !l.starts_with('-')
            && !l.ends_with('-')
    };
    if !sub.is_empty() && !sub.split('.').all(ok_label) {
        return Err("subdomain must be DNS labels (letters, digits, '-')".into());
    }
    if zone.is_empty() || !zone.split('.').all(ok_label) {
        return Err("invalid zone name".into());
    }
    Ok(if sub.is_empty() {
        zone
    } else {
        format!("{sub}.{zone}")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fqdns() {
        assert_eq!(fqdn("Hub", "Example.com").unwrap(), "hub.example.com");
        assert_eq!(fqdn("", "example.com").unwrap(), "example.com");
        assert_eq!(fqdn("a.b", "example.com").unwrap(), "a.b.example.com");
        assert!(fqdn("bad_name", "example.com").is_err());
        assert!(fqdn("-x", "example.com").is_err());
        assert!(fqdn("x", "").is_err());
    }
}
