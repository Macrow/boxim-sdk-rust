use crate::api::BoxIMAPI;
use crate::models::{ConnectionConfig, Message};
use futures::{SinkExt, StreamExt};
use log::{debug, error, info, warn};
use serde_json::Value;
use std::sync::Arc;
use tokio::sync::{Mutex, RwLock};
use tokio::time::{Duration, sleep};
use tokio_tungstenite::{connect_async, tungstenite::protocol::Message as WsMessage};

type MessageHandler = Box<dyn Fn(&Message) + Send + Sync>;
type ConnectionHandler = Box<dyn Fn() + Send + Sync>;

pub struct BoxIMClient {
    config: ConnectionConfig,
    api: Arc<Mutex<BoxIMAPI>>,
    message_handlers: Arc<RwLock<Vec<MessageHandler>>>,
    connect_handlers: Arc<RwLock<Vec<ConnectionHandler>>>,
    disconnect_handlers: Arc<RwLock<Vec<ConnectionHandler>>>,
    running: Arc<RwLock<bool>>,
}

impl BoxIMClient {
    pub fn new(config: ConnectionConfig, api: Arc<Mutex<BoxIMAPI>>) -> Self {
        BoxIMClient {
            config,
            api,
            message_handlers: Arc::new(RwLock::new(Vec::new())),
            connect_handlers: Arc::new(RwLock::new(Vec::new())),
            disconnect_handlers: Arc::new(RwLock::new(Vec::new())),
            running: Arc::new(RwLock::new(false)),
        }
    }

    pub async fn on_message<F>(&self, handler: F)
    where
        F: Fn(&Message) + Send + Sync + 'static,
    {
        let mut handlers = self.message_handlers.write().await;
        handlers.push(Box::new(handler));
    }

    pub async fn on_connect<F>(&self, handler: F)
    where
        F: Fn() + Send + Sync + 'static,
    {
        let mut handlers = self.connect_handlers.write().await;
        handlers.push(Box::new(handler));
    }

    pub async fn on_disconnect<F>(&self, handler: F)
    where
        F: Fn() + Send + Sync + 'static,
    {
        let mut handlers = self.disconnect_handlers.write().await;
        handlers.push(Box::new(handler));
    }

    pub async fn start(&self) -> Result<(), Box<dyn std::error::Error>> {
        let mut running = self.running.write().await;
        if *running {
            return Ok(());
        }
        *running = true;
        drop(running); // Release lock

        // Login if needed
        {
            let mut api = self.api.lock().await;
            if api.access_token.is_none() {
                api.login().await?;
            }
        }

        let config = self.config.clone();
        let api = self.api.clone();
        let running = self.running.clone();
        let message_handlers = self.message_handlers.clone();
        let connect_handlers = self.connect_handlers.clone();
        let disconnect_handlers = self.disconnect_handlers.clone();

        tokio::spawn(async move {
            Self::connection_loop(
                config,
                api,
                running,
                message_handlers,
                connect_handlers,
                disconnect_handlers,
            )
            .await;
        });

        Ok(())
    }

    pub async fn stop(&self) {
        let mut running = self.running.write().await;
        *running = false;
    }

    async fn connection_loop(
        config: ConnectionConfig,
        api: Arc<Mutex<BoxIMAPI>>,
        running: Arc<RwLock<bool>>,
        message_handlers: Arc<RwLock<Vec<MessageHandler>>>,
        connect_handlers: Arc<RwLock<Vec<ConnectionHandler>>>,
        disconnect_handlers: Arc<RwLock<Vec<ConnectionHandler>>>,
    ) {
        let mut reconnect_count = 0;

        while *running.read().await {
            let token = {
                let api_guard = api.lock().await;
                api_guard.access_token.clone()
            };

            if let Some(access_token) = token {
                let ws_url = config
                    .platform_url
                    .replace("http://", "ws://")
                    .replace("https://", "wss://")
                    + "/im";

                info!("Connecting to WebSocket: {}", ws_url);
                match connect_async(&ws_url).await {
                    Ok((ws_stream, _)) => {
                        info!("WebSocket connected");
                        reconnect_count = 0;
                        let (mut write, mut read) = ws_stream.split();

                        // Send login message
                        let login_msg = serde_json::json!({
                            "cmd": 0,
                            "data": {
                                "accessToken": access_token
                            }
                        });
                        if let Err(e) = write
                            .send(WsMessage::Text(login_msg.to_string().into()))
                            .await
                        {
                            error!("Failed to send login message: {}", e);
                            continue;
                        }

                        // Trigger connect handlers
                        {
                            let handlers = connect_handlers.read().await;
                            for handler in handlers.iter() {
                                handler();
                            }
                        }

                        // Heartbeat task
                        let write = Arc::new(Mutex::new(write));
                        let write_clone = write.clone();
                        let running_clone = running.clone();
                        let heartbeat_handle = tokio::spawn(async move {
                            while *running_clone.read().await {
                                sleep(Duration::from_secs(30)).await;
                                let mut w = write_clone.lock().await;
                                if let Err(e) = w.send(WsMessage::Ping(vec![].into())).await {
                                    debug!("Heartbeat failed: {}", e);
                                    break;
                                }
                            }
                        });

                        // Read loop
                        while let Some(msg) = read.next().await {
                            match msg {
                                Ok(WsMessage::Text(text)) => {
                                    if let Ok(data) = serde_json::from_str::<Value>(&text) {
                                        // Try to parse cmd as i64 or string
                                        let cmd = data.get("cmd").and_then(|c| {
                                            c.as_i64().or_else(|| {
                                                c.as_str().and_then(|s| s.parse::<i64>().ok())
                                            })
                                        });

                                        // cmd 3 (private) or 4 (group)
                                        if let Some(c) = cmd {
                                            if c == 3 || c == 4 {
                                                if let Some(msg_data) = data.get("data") {
                                                    // Parse message
                                                    // Note: We need to adapt from_api_response or implement custom deserialization
                                                    // Message struct expects specific fields.
                                                    // Let's rely on serde to do its best
                                                    match serde_json::from_value::<Message>(msg_data.clone()) {
                                                        Ok(mut message) => {
                                                            message.cmd = Some(c as i32);

                                                            // Notify handlers
                                                            let handlers = message_handlers.read().await;
                                                            for handler in handlers.iter() {
                                                                handler(&message);
                                                            }
                                                        }
                                                        Err(e) => {
                                                            error!("Failed to deserialize BoxIM message: {}. Data: {:?}", e, msg_data);
                                                        }
                                                    }
                                                } else {
                                                    warn!("BoxIM message missing 'data' field: {:?}", data);
                                                }
                                            }
                                        } else {
                                            // Optional: log other commands at debug
                                            debug!("Ignored BoxIM command: {:?}", cmd);
                                        }
                                    } else {
                                        error!("Failed to parse BoxIM WebSocket message as JSON: {}", text);
                                    }
                                }
                                Ok(WsMessage::Close(_)) => {
                                    warn!("WebSocket closed by server");
                                    break;
                                }
                                Err(e) => {
                                    error!("WebSocket error: {}", e);
                                    break;
                                }
                                _ => {}
                            }
                        }

                        heartbeat_handle.abort();

                        // Trigger disconnect handlers
                        {
                            let handlers = disconnect_handlers.read().await;
                            for handler in handlers.iter() {
                                handler();
                            }
                        }
                    }
                    Err(e) => {
                        error!("WebSocket connection failed: {}", e);
                    }
                }
            }

            if !*running.read().await {
                break;
            }

            reconnect_count += 1;
            if reconnect_count > config.max_reconnect_attempts {
                error!("Max reconnect attempts reached");
                // sleep longer? or stop?
                sleep(Duration::from_secs(30)).await;
            } else {
                let backoff = u64::min(2u64.pow(reconnect_count), 30);
                info!("Reconnecting in {} seconds...", backoff);
                sleep(Duration::from_secs(backoff)).await;

                // Try refresh token
                {
                    let mut api_guard = api.lock().await;
                    if let Err(e) = api_guard.login().await {
                        error!("Relogin failed during reconnect: {}", e);
                    }
                }
            }
        }
    }
}
