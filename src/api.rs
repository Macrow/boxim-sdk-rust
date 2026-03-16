use crate::models::{BotProfile, ConnectionConfig, Group, Message};
use base64::{Engine as _, engine::general_purpose};
use log::{info, warn};
use reqwest::{Client, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::{SystemTime, UNIX_EPOCH};
use thiserror::Error;

#[derive(Error, Debug)]
pub enum BoxIMAPIError {
    #[error("HTTP Request failed: {0}")]
    RequestError(#[from] reqwest::Error),
    #[error("API Error {code}: {message}")]
    ApiError { code: i32, message: String },
    #[error("Status {0}: {1}")]
    StatusError(StatusCode, String),
    #[error("{0}")]
    Other(String),
}

pub struct BoxIMAPI {
    config: ConnectionConfig,
    client: Client,
    pub access_token: Option<String>,
    pub refresh_token: Option<String>,
    pub user_id: Option<i64>,
}

#[derive(Deserialize)]
struct ApiResponse<T> {
    code: i32,
    message: String,
    data: Option<T>,
}

#[derive(Deserialize)]
struct LoginResponse {
    #[serde(rename = "accessToken")]
    access_token: String,
    #[serde(rename = "refreshToken")]
    refresh_token: String,
}

#[derive(Serialize)]
struct SendMessageRequest {
    #[serde(rename = "tmpId")]
    tmp_id: String,
    content: String,
    #[serde(rename = "type")]
    msg_type: u8,
    #[serde(rename = "recvId", skip_serializing_if = "Option::is_none")]
    recv_id: Option<i64>,
    #[serde(rename = "groupId", skip_serializing_if = "Option::is_none")]
    group_id: Option<i64>,
    #[serde(rename = "atUserIds", skip_serializing_if = "Option::is_none")]
    at_user_ids: Option<Vec<i64>>,
}

impl BoxIMAPI {
    pub fn new(mut config: ConnectionConfig) -> Self {
        config.validate();
        let client = Client::builder()
            .timeout(std::time::Duration::from_secs_f64(config.timeout))
            .build()
            .unwrap_or_default();

        BoxIMAPI {
            config,
            client,
            access_token: None,
            refresh_token: None,
            user_id: None,
        }
    }

    async fn request<T, R>(
        &mut self,
        method: reqwest::Method,
        endpoint: &str,
        body: Option<&T>,
        params: Option<&[(&str, &str)]>,
        require_auth: bool,
        retry_count: u32,
    ) -> Result<R, BoxIMAPIError>
    where
        T: Serialize + ?Sized,
        R: serde::de::DeserializeOwned,
    {
        let url = format!("{}{}", self.config.platform_url, endpoint);
        let mut request_builder = self.client.request(method.clone(), &url);

        if require_auth {
            if let Some(token) = &self.access_token {
                request_builder = request_builder.header("accessToken", token);
            }
        }

        if let Some(b) = body {
            request_builder = request_builder.json(b);
        }

        if let Some(p) = params {
            request_builder = request_builder.query(p);
        }

        info!("Request: {} {}", method, url);

        let response = request_builder.send().await?;
        let status = response.status();

        if status.is_success() {
            let api_resp: ApiResponse<R> = response.json().await?;
            if api_resp.code == 200 {
                Ok(api_resp
                    .data
                    .ok_or_else(|| BoxIMAPIError::Other("No data".to_string()))?)
            } else {
                Err(BoxIMAPIError::ApiError {
                    code: api_resp.code,
                    message: api_resp.message,
                })
            }
        } else if status == StatusCode::UNAUTHORIZED && retry_count < self.config.max_retries {
            warn!("Token expired, refreshing...");
            self.login().await?;
            // Recursive call with incremented retry count
            // Note: In Rust async recursion needs boxing or `async-recursion` crate.
            // For simplicity, we'll just do one level of retry manually here or rely on the caller loop.
            // But since I cannot easily do async recursion without crate, I will just fail here and let the caller handle it or implement a loop.
            // Actually, let's implement a simple loop inside this function is hard because of mut self borrowing.
            // I will use a simple "if retry" block.
            Err(BoxIMAPIError::StatusError(
                status,
                "Unauthorized".to_string(),
            ))
        } else {
            let text = response.text().await.unwrap_or_default();
            Err(BoxIMAPIError::StatusError(status, text))
        }
    }

    // Wrapper for request with retry logic for 401
    async fn request_with_retry<T, R>(
        &mut self,
        method: reqwest::Method,
        endpoint: &str,
        body: Option<&T>,
        params: Option<&[(&str, &str)]>,
        require_auth: bool,
    ) -> Result<R, BoxIMAPIError>
    where
        T: Serialize + ?Sized,
        R: serde::de::DeserializeOwned,
    {
        match self
            .request(method.clone(), endpoint, body, params, require_auth, 0)
            .await
        {
            Ok(r) => Ok(r),
            Err(BoxIMAPIError::StatusError(StatusCode::UNAUTHORIZED, _)) if require_auth => {
                self.login().await?;
                self.request(method, endpoint, body, params, require_auth, 1)
                    .await
            }
            Err(e) => Err(e),
        }
    }

    pub async fn login(&mut self) -> Result<(), BoxIMAPIError> {
        let endpoint = "/api/login";
        let url = format!("{}{}", self.config.platform_url, endpoint);
        let body = serde_json::json!({
            "userName": self.config.username,
            "password": self.config.password,
            "terminal": 2
        });

        info!("Login request to {}", url);

        let response = self.client.post(&url).json(&body).send().await?;

        let status = response.status();
        if status.is_success() {
            let api_resp: ApiResponse<LoginResponse> = response.json().await?;
            if api_resp.code == 200 {
                if let Some(data) = api_resp.data {
                    self.access_token = Some(data.access_token.clone());
                    self.refresh_token = Some(data.refresh_token);

                    // Decode JWT
                    if let Some(claims) = self.decode_jwt(&data.access_token) {
                        if let Some(uid) = claims.get("userId").and_then(|v| v.as_i64()) {
                            self.user_id = Some(uid);
                        } else if let Some(info_str) = claims.get("info").and_then(|v| v.as_str()) {
                            if let Ok(info) = serde_json::from_str::<Value>(info_str) {
                                self.user_id = info.get("userId").and_then(|v| v.as_i64());
                            }
                        }
                    }

                    info!("Login successful, user_id: {:?}", self.user_id);
                    Ok(())
                } else {
                    Err(BoxIMAPIError::Other(
                        "Login response missing data".to_string(),
                    ))
                }
            } else {
                Err(BoxIMAPIError::ApiError {
                    code: api_resp.code,
                    message: api_resp.message,
                })
            }
        } else {
            let text = response.text().await.unwrap_or_default();
            Err(BoxIMAPIError::StatusError(status, text))
        }
    }

    fn decode_jwt(&self, token: &str) -> Option<Value> {
        let parts: Vec<&str> = token.split('.').collect();
        if parts.len() != 3 {
            return None;
        }
        let payload_part = parts[1];
        let decoded = general_purpose::URL_SAFE_NO_PAD.decode(payload_part).ok()?;
        serde_json::from_slice(&decoded).ok()
    }

    pub async fn get_user_list(
        &mut self,
        page: i32,
        size: i32,
    ) -> Result<Vec<BotProfile>, BoxIMAPIError> {
        let endpoint = "/api/user/list";
        let page_str = page.to_string();
        let size_str = size.to_string();
        let params = vec![("current", page_str.as_str()), ("size", size_str.as_str())];

        let resp: Value = self
            .request_with_retry(
                reqwest::Method::GET,
                endpoint,
                None::<&()>,
                Some(&params),
                true,
            )
            .await?;

        let mut bots = Vec::new();
        if let Some(records) = resp.get("records").and_then(|r| r.as_array()) {
            for r in records {
                // Manually map to handle flexible fields if needed, or just use serde
                if let Ok(mut profile) = serde_json::from_value::<BotProfile>(r.clone()) {
                    if !profile.introduction.is_empty() {
                        profile.parse_capabilities();
                        bots.push(profile);
                    }
                }
            }
        }
        Ok(bots)
    }

    pub async fn search_users(&mut self, keyword: &str) -> Result<Vec<BotProfile>, BoxIMAPIError> {
        let all_users = self.get_user_list(1, 1000).await?;
        let keyword_lower = keyword.to_lowercase();

        Ok(all_users
            .into_iter()
            .filter(|u| {
                u.username.to_lowercase().contains(&keyword_lower)
                    || u.nickname.to_lowercase().contains(&keyword_lower)
                    || u.introduction.to_lowercase().contains(&keyword_lower)
            })
            .collect())
    }

    pub async fn create_group(
        &mut self,
        name: &str,
        notice: &str,
        invite_ids: Option<Vec<i64>>,
    ) -> Result<Group, BoxIMAPIError> {
        let endpoint = "/api/group/create";
        let body = serde_json::json!({
            "name": name,
            "notice": notice,
            "inviteIds": invite_ids.unwrap_or_default()
        });

        self.request_with_retry(reqwest::Method::POST, endpoint, Some(&body), None, true)
            .await
    }

    pub async fn send_private_message(
        &mut self,
        recv_id: i64,
        content: &str,
    ) -> Result<(), BoxIMAPIError> {
        let endpoint = "/api/message/private/send";
        let body = SendMessageRequest {
            tmp_id: self.generate_tmp_id(),
            content: content.to_string(),
            msg_type: 0,
            recv_id: Some(recv_id),
            group_id: None,
            at_user_ids: None,
        };

        // The API returns void/null on success usually, or some data we ignore
        let _: Value = self
            .request_with_retry(reqwest::Method::POST, endpoint, Some(&body), None, true)
            .await?;
        Ok(())
    }

    pub async fn send_group_message(
        &mut self,
        group_id: i64,
        content: &str,
        at_user_ids: Option<Vec<i64>>,
    ) -> Result<(), BoxIMAPIError> {
        let endpoint = "/api/message/group/send";
        let body = SendMessageRequest {
            tmp_id: self.generate_tmp_id(),
            content: content.to_string(),
            msg_type: 0,
            recv_id: None,
            group_id: Some(group_id),
            at_user_ids,
        };
        let _: Value = self
            .request_with_retry(reqwest::Method::POST, endpoint, Some(&body), None, true)
            .await?;
        Ok(())
    }

    pub async fn get_group_messages(
        &mut self,
        group_id: i64,
        page: i32,
        size: i32,
    ) -> Result<Vec<Message>, BoxIMAPIError> {
        let endpoint = "/api/message/group/list";
        let body = serde_json::json!({
            "groupId": group_id,
            "current": page,
            "size": size
        });

        let resp: Value = self
            .request_with_retry(reqwest::Method::POST, endpoint, Some(&body), None, true)
            .await?;

        let mut messages = Vec::new();
        if let Some(records) = resp.get("records").and_then(|r| r.as_array()) {
            for r in records {
                if let Ok(msg) = serde_json::from_value::<Message>(r.clone()) {
                    messages.push(msg);
                }
            }
        }
        Ok(messages)
    }

    fn generate_tmp_id(&self) -> String {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis();
        now.to_string()
    }
}
