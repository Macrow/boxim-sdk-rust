use crate::api::BoxIMAPI;
use crate::models::ConnectionConfig;
use crate::provider::BoxIMProvider;
use std::sync::Arc;
use tokio::sync::{Mutex, OnceCell};

pub struct GlobalBoxIMManager {
    pub api: Arc<Mutex<BoxIMAPI>>,
    pub provider: Arc<Mutex<BoxIMProvider>>,
}

static MANAGER: OnceCell<Arc<GlobalBoxIMManager>> = OnceCell::const_new();

impl GlobalBoxIMManager {
    pub async fn initialize(config: ConnectionConfig) -> Result<Arc<Self>, Box<dyn std::error::Error + Send + Sync>> {
        MANAGER
            .get_or_try_init(|| async {
                let api = Arc::new(Mutex::new(BoxIMAPI::new(config.clone())));
                {
                    let mut api_lock = api.lock().await;
                    api_lock.login().await.map_err(|e| Box::new(e) as Box<dyn std::error::Error + Send + Sync>)?;
                }

                let provider = Arc::new(Mutex::new(BoxIMProvider::new(config.clone())));

                Ok(Arc::new(GlobalBoxIMManager { api, provider }))
            })
            .await
            .cloned()
    }

    pub fn get() -> Option<Arc<Self>> {
        MANAGER.get().cloned()
    }
}