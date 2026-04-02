use serde::{Deserialize, Deserializer, Serialize};
use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

fn deserialize_string_or_number<'de, D>(deserializer: D) -> Result<i64, D::Error>
where
    D: Deserializer<'de>,
{
    let v = serde_json::Value::deserialize(deserializer)?;
    match v {
        serde_json::Value::Number(n) => n
            .as_i64()
            .ok_or_else(|| serde::de::Error::custom("Invalid number")),
        serde_json::Value::String(s) => s.parse::<i64>().map_err(serde::de::Error::custom),
        _ => Err(serde::de::Error::custom("Expected number or string")),
    }
}

fn deserialize_option_string_or_number<'de, D>(deserializer: D) -> Result<Option<i64>, D::Error>
where
    D: Deserializer<'de>,
{
    let v = serde_json::Value::deserialize(deserializer)?;
    match v {
        serde_json::Value::Number(n) => Ok(n.as_i64()),
        serde_json::Value::String(s) => Ok(s.parse::<i64>().ok()),
        serde_json::Value::Null => Ok(None),
        _ => Ok(None),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
#[serde(from = "u8")]
pub enum MessageType {
    Text = 0,
    Image = 1,
    File = 2,
    Audio = 3,
    Video = 4,

    // System message types
    Recall = 10,
    Readed = 11,
    Receipt = 12,
    TipTime = 20,
    TipText = 21,

    Unknown = 99,
}

impl From<u8> for MessageType {
    fn from(value: u8) -> Self {
        match value {
            0 => MessageType::Text,
            1 => MessageType::Image,
            2 => MessageType::File,
            3 => MessageType::Audio,
            4 => MessageType::Video,
            10 => MessageType::Recall,
            11 => MessageType::Readed,
            12 => MessageType::Receipt,
            20 => MessageType::TipTime,
            21 => MessageType::TipText,
            _ => MessageType::Unknown,
        }
    }
}

impl MessageType {
    pub fn is_system_message(&self) -> bool {
        matches!(
            self,
            MessageType::Recall
                | MessageType::Readed
                | MessageType::Receipt
                | MessageType::TipTime
                | MessageType::TipText
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BotProfile {
    #[serde(rename = "userId")]
    pub user_id: i64,
    #[serde(rename = "userName")]
    pub username: String,
    #[serde(rename = "nickName")]
    pub nickname: String,
    #[serde(default)]
    pub introduction: String,
    #[serde(default)]
    pub avatar: String,
    #[serde(default)]
    pub capabilities: Vec<String>,
}

impl BotProfile {
    pub fn new(
        user_id: i64,
        username: String,
        nickname: String,
        introduction: String,
        avatar: String,
    ) -> Self {
        let mut profile = BotProfile {
            user_id,
            username,
            nickname,
            introduction,
            avatar,
            capabilities: Vec::new(),
        };
        profile.parse_capabilities();
        profile
    }

    pub fn parse_capabilities(&mut self) {
        let intro_lower = self.introduction.to_lowercase();
        let mut caps = Vec::new();

        let keywords_map: HashMap<&str, Vec<&str>> = HashMap::from([
            ("物流", vec!["logistics", "物流", "快递", "配送", "发货"]),
            ("订单", vec!["order", "订单", "下单", "购买"]),
            ("财务", vec!["finance", "财务", "报销", "发票", "付款"]),
            ("技术", vec!["tech", "技术", "开发", "编程", "bug"]),
            ("客服", vec!["service", "客服", "售后", "投诉", "退换"]),
            ("库存", vec!["stock", "库存", "存货", "仓储", "缺货"]),
        ]);

        for (cap, keywords) in keywords_map {
            if keywords.iter().any(|&kw| intro_lower.contains(kw)) {
                caps.push(cap.to_string());
            }
        }
        self.capabilities = caps;
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Message {
    #[serde(default, deserialize_with = "deserialize_option_string_or_number")]
    pub id: Option<i64>,
    #[serde(
        rename = "senderId",
        alias = "sendId",
        default,
        deserialize_with = "deserialize_string_or_number"
    )]
    pub sender_id: i64,
    #[serde(rename = "senderName", alias = "sendNickName", default)]
    pub sender_name: String,
    #[serde(default)]
    pub content: String,
    #[serde(rename = "type", default = "default_message_type")]
    pub msg_type: MessageType,
    #[serde(
        rename = "groupId",
        default,
        deserialize_with = "deserialize_option_string_or_number"
    )]
    pub group_id: Option<i64>,
    #[serde(
        rename = "recvId",
        default,
        deserialize_with = "deserialize_option_string_or_number"
    )]
    pub recv_id: Option<i64>,
    #[serde(
        rename = "sendTime",
        alias = "createTime",
        default = "current_timestamp",
        deserialize_with = "deserialize_string_or_number"
    )]
    pub timestamp: i64,
    #[serde(rename = "atUserIds", default)]
    pub at_user_ids: Vec<i64>,
    #[serde(default)]
    pub cmd: Option<i32>, // WebSocket command: 3=private, 4=group
}

fn default_message_type() -> MessageType {
    MessageType::Text
}

fn current_timestamp() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

impl Message {
    pub fn is_group_message(&self) -> bool {
        if let Some(cmd) = self.cmd {
            if cmd == 4 {
                return true;
            }
            if cmd == 3 {
                return false;
            }
        }
        self.group_id.is_some()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Group {
    pub id: i64,
    pub name: String,
    #[serde(default)]
    pub notice: String,
    #[serde(rename = "ownerId", default)]
    pub owner_id: i64,
    #[serde(rename = "memberCount", default)]
    pub member_count: i32,
    #[serde(rename = "createTime", default = "current_timestamp")]
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CollaborationSession {
    pub session_id: String,
    pub group_id: String,
    pub problem: String,
    pub original_message: String,
    pub customer_id: String,
    pub customer_name: String,
    pub matched_bots: Vec<BotProfile>,
    pub status: String, // pending, processing, completed
    pub results: Vec<serde_json::Value>,
    pub channel: Option<String>,
    pub chat_id: Option<String>,
    #[serde(default = "current_timestamp")]
    pub created_at: i64,
    #[serde(default = "current_timestamp")]
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CollaborationConfig {
    #[serde(default = "default_wait_timeout")]
    pub wait_timeout: u64,
    #[serde(default = "default_max_bots")]
    pub max_bots: u32,
}

fn default_wait_timeout() -> u64 {
    120
}

fn default_max_bots() -> u32 {
    3
}

impl Default for CollaborationConfig {
    fn default() -> Self {
        Self {
            wait_timeout: default_wait_timeout(),
            max_bots: default_max_bots(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectionConfig {
    pub platform_url: String,
    pub username: String,
    pub password: String,
    #[serde(default)]
    pub ws_url: String,
    #[serde(default = "default_timeout")]
    pub timeout: f64,
    #[serde(default = "default_max_retries")]
    pub max_retries: u32,
    #[serde(default = "default_reconnect_interval")]
    pub reconnect_interval: f64,
    #[serde(default = "default_max_reconnect_attempts")]
    pub max_reconnect_attempts: u32,
    #[serde(default)]
    pub collaboration: CollaborationConfig,
}

fn default_timeout() -> f64 {
    30.0
}
fn default_max_retries() -> u32 {
    3
}
fn default_reconnect_interval() -> f64 {
    5.0
}
fn default_max_reconnect_attempts() -> u32 {
    5
}

impl ConnectionConfig {
    pub fn validate(&mut self) {
        if !self.platform_url.starts_with("http") {
            self.platform_url = format!("http://{}", self.platform_url);
        }
        if self.platform_url.ends_with('/') {
            self.platform_url.pop();
        }
        if !self.ws_url.is_empty() && self.ws_url.ends_with('/') {
            self.ws_url.pop();
        }
    }

    pub fn ws_base_url(&self) -> String {
        if !self.ws_url.is_empty() {
            return self.ws_url.clone();
        }

        let mut ws_url = self.platform_url.replace("http://", "ws://");
        if ws_url.starts_with("https://") {
            ws_url = ws_url.replace("https://", "wss://");
        }
        format!("{}/im", ws_url)
    }
}
