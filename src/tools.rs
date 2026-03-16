use crate::api::BoxIMAPI;
use crate::models::{BotProfile, Group};
use std::sync::Arc;
use tokio::sync::Mutex;

pub struct BoxIMTools {
    api: Arc<Mutex<BoxIMAPI>>,
}

impl BoxIMTools {
    pub fn new(api: Arc<Mutex<BoxIMAPI>>) -> Self {
        BoxIMTools { api }
    }

    pub async fn create_group(
        &self,
        name: &str,
        notice: &str,
        invite_ids: Option<Vec<i64>>,
    ) -> Result<Group, Box<dyn std::error::Error>> {
        let mut api = self.api.lock().await;
        let group = api.create_group(name, notice, invite_ids).await?;
        Ok(group)
    }

    pub async fn get_all_bots(&self) -> Result<Vec<BotProfile>, Box<dyn std::error::Error>> {
        let mut api = self.api.lock().await;
        let bots = api.get_user_list(1, 1000).await?;
        Ok(bots)
    }

    pub async fn search_bots(
        &self,
        keyword: &str,
    ) -> Result<Vec<BotProfile>, Box<dyn std::error::Error>> {
        let mut api = self.api.lock().await;
        let bots = api.search_users(keyword).await?;
        Ok(bots)
    }

    pub async fn match_bots_by_problem(
        &self,
        problem: &str,
        all_bots: Option<Vec<BotProfile>>,
    ) -> Result<Vec<BotProfile>, Box<dyn std::error::Error>> {
        let bots = match all_bots {
            Some(b) => b,
            None => self.get_all_bots().await?,
        };

        let problem_lower = problem.to_lowercase();
        // Map problem keywords to capability names
        let cap_map = vec![
            (
                "物流",
                vec!["logistics", "物流", "快递", "配送", "发货", "运输", "送货"],
            ),
            ("订单", vec!["order", "订单", "下单", "购买", "订货"]),
            (
                "库存",
                vec!["stock", "库存", "存货", "仓储", "缺货", "补货"],
            ),
            (
                "客服",
                vec!["service", "客服", "售后", "投诉", "退换", "退货"],
            ),
            (
                "退款",
                vec!["refund", "退款", "退货", "退换", "退钱", "返还"],
            ),
            (
                "支付",
                vec!["payment", "支付", "付款", "收银", "转账", "结账"],
            ),
            (
                "数据分析",
                vec!["data", "分析", "统计", "报表", "数据", "报告"],
            ),
            (
                "技术",
                vec!["tech", "技术", "开发", "编程", "bug", "错误", "故障"],
            ),
            (
                "人事",
                vec!["hr", "人事", "招聘", "员工", "考勤", "请假", "入职"],
            ),
            (
                "财务",
                vec!["finance", "财务", "报销", "发票", "预算", "付款", "收款"],
            ),
        ];

        let mut required_caps = Vec::new();
        for (cap, kws) in cap_map {
            if kws.iter().any(|k| problem_lower.contains(k)) {
                required_caps.push(cap.to_string());
            }
        }

        let mut matched = Vec::new();
        for bot in &bots {
            if bot.capabilities.iter().any(|c| required_caps.contains(c)) {
                matched.push(bot.clone());
            }
        }

        // Fallback
        if matched.is_empty() {
            for bot in bots.iter().take(3) {
                if !bot.introduction.is_empty() {
                    matched.push(bot.clone());
                }
            }
        }

        Ok(matched)
    }
}
