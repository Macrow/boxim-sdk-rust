use crate::api::BoxIMAPI;
use crate::client::BoxIMClient;
use crate::models::{ConnectionConfig, Message};
use crate::tools::BoxIMTools;
use std::sync::Arc;
use tokio::sync::Mutex;

pub struct BoxIMProvider {
    pub api: Arc<Mutex<BoxIMAPI>>,
    pub client: BoxIMClient,
    pub tools: BoxIMTools,
}

impl BoxIMProvider {
    pub fn new(config: ConnectionConfig) -> Self {
        let api = Arc::new(Mutex::new(BoxIMAPI::new(config.clone())));
        let client = BoxIMClient::new(config, api.clone());
        let tools = BoxIMTools::new(api.clone());

        BoxIMProvider {
            api,
            client,
            tools,
        }
    }

    pub async fn connect(&self) -> Result<(), Box<dyn std::error::Error>> {
        self.client.start().await
    }

    pub async fn disconnect(&self) {
        self.client.stop().await;
    }

    pub async fn send_message(
        &self,
        content: &str,
        group_id: Option<i64>,
        recv_id: Option<i64>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let mut api = self.api.lock().await;
        if let Some(gid) = group_id {
            api.send_group_message(gid, content, None).await?;
        } else if let Some(rid) = recv_id {
            api.send_private_message(rid, content).await?;
        }
        Ok(())
    }
    
    pub async fn on_message<F>(&self, handler: F)
    where
        F: Fn(&Message) + Send + Sync + 'static,
    {
        self.client.on_message(handler).await;
    }
}
