use anyhow::{Context, Result};
use rutis::{Ctx, Plugin, host::CtxHost};

#[derive(Clone, Copy, PartialEq)]
pub struct Page {
    pub id: &'static str,
    pub title: &'static str,
    pub address: &'static str,
    pub protocol: &'static str,
    pub url: &'static str,
    pub model: &'static str,
    pub form: Form,
}

mod connection;
pub use connection::{Connection, Field, Form};

struct Provider<const INDEX: usize>(Page);
struct Registered<const INDEX: usize>(Page);
impl<const INDEX: usize> Plugin for Provider<INDEX> {
    type Deps = ();
    async fn apply(&self, ctx: &Ctx, (): ()) -> rutis::Result {
        ctx.provide(Registered::<INDEX>(self.0))?;
        Ok(())
    }
}
mod anthropic;
pub mod codex;
pub(crate) mod defaults;
mod gemini;
mod magpie;
pub(crate) mod models;
mod openai;
pub mod options;
pub(crate) mod pi;
pub(crate) mod profiles;
pub(crate) mod toml_models;

pub fn pages() -> Result<Vec<Page>> {
    tokio::runtime::Runtime::new()?.block_on(async {
        let convert = |err: rutis::Error| anyhow::anyhow!("{err}");
        let ctx = Ctx::root().map_err(convert)?;
        let mut pages = vec![];
        macro_rules! load {
            ($index:literal,$page:expr) => {{
                let plugin = ctx.plugin(Provider::<$index>($page));
                (&plugin).await.map_err(|err| anyhow::anyhow!("{err}"))?;
                pages.push(ctx.get::<Registered<$index>>().context("未加载提供商")?.0);
            }};
        }
        load!(0, magpie::PAGE);
        load!(1, openai::PAGE);
        load!(2, anthropic::PAGE);
        load!(28, gemini::PAGE);
        macro_rules! vendor {
            ($index:literal,$id:literal,$title:literal,$url:literal,$model:literal) => {
                load!(
                    $index,
                    Page {
                        id: $id,
                        title: $title,
                        url: $url,
                        model: $model,
                        ..anthropic::PAGE
                    }
                )
            };
        }
        vendor!(
            3,
            "deepseek",
            "DeepSeek",
            "https://api.deepseek.com/anthropic",
            "deepseek-flash"
        );
        vendor!(
            4,
            "kimi",
            "Kimi 月之暗面",
            "https://api.moonshot.cn/anthropic",
            "kimi-k3.1-pro"
        );
        vendor!(
            5,
            "zhipu",
            "智谱 GLM",
            "https://open.bigmodel.cn/api/anthropic",
            "glm-5.3"
        );
        vendor!(
            6,
            "minimax",
            "MiniMax",
            "https://api.minimax.cn/anthropic",
            "MiniMax-M4"
        );
        vendor!(
            7,
            "qwen",
            "阿里云百炼",
            "https://dashscope.aliyuncs.com/apps/anthropic",
            ""
        );
        vendor!(
            8,
            "doubao",
            "火山方舟",
            "https://ark.cn-beijing.volces.com/api/compatible",
            "doubao-seed-2-1-pro-260915"
        );
        vendor!(
            9,
            "stepfun",
            "阶跃星辰 Step Plan",
            "https://api.stepfun.com/step_plan",
            "step-5-preview"
        );
        vendor!(
            10,
            "siliconflow",
            "硅基流动",
            "https://api.siliconflow.cn",
            "deepseek-ai/DeepSeek-V4-Flash"
        );
        vendor!(
            11,
            "baidu",
            "百度千帆 Coding",
            "https://qianfan.baidubce.com/anthropic/coding",
            "qianfan-code-latest"
        );
        vendor!(
            12,
            "tencent",
            "腾讯 TokenHub",
            "https://tokenhub.tencentmaas.com/plan/anthropic",
            "tc-code-latest"
        );
        vendor!(
            13,
            "xiaomimimo",
            "小米 MiMo",
            "https://api.xiaomimimo.com/anthropic",
            "mimo-v2.6-pro"
        );
        vendor!(
            14,
            "longcat-color",
            "美团 LongCat",
            "https://api.longcat.chat/anthropic",
            "LongCat-2.0"
        );
        vendor!(
            15,
            "ppio",
            "派欧云 PPIO",
            "https://api.ppio.com/anthropic",
            "deepseek/deepseek-v4.1-flash"
        );
        macro_rules! chat {
            ($index:literal,$id:literal,$title:literal,$url:literal) => {
                load!(
                    $index,
                    Page {
                        id: $id,
                        title: $title,
                        address: "Chat Completions API 基址，不含 /chat/completions",
                        protocol: "chat",
                        url: $url,
                        model: "",
                        form: Form::API
                    }
                )
            };
        }
        chat!(16, "chat", "OpenAI Chat Completions", "");
        chat!(
            17,
            "deepseek-chat",
            "DeepSeek · Chat",
            "https://api.deepseek.com/v1"
        );
        chat!(
            18,
            "kimi-chat",
            "Moonshot · Chat",
            "https://api.moonshot.cn/v1"
        );
        chat!(
            19,
            "zhipu-chat",
            "GLM Coding · Chat",
            "https://open.bigmodel.cn/api/coding/paas/v4"
        );
        chat!(
            20,
            "doubao-chat",
            "火山方舟 · Chat",
            "https://ark.cn-beijing.volces.com/api/v3"
        );
        chat!(
            21,
            "siliconflow-chat",
            "SiliconFlow · Chat",
            "https://api.siliconflow.cn/v1"
        );
        chat!(
            22,
            "stepfun-chat",
            "Step Plan · Chat",
            "https://api.stepfun.com/step_plan/v1"
        );
        chat!(
            23,
            "xiaomimimo-chat",
            "MiMo · Chat",
            "https://api.xiaomimimo.com/v1"
        );
        chat!(
            24,
            "longcat-color-chat",
            "LongCat · Chat",
            "https://api.longcat.chat/openai/v1"
        );
        chat!(
            25,
            "ppio-chat",
            "PPIO · Chat",
            "https://api.ppio.com/openai/v1"
        );
        chat!(
            26,
            "baidu-chat",
            "百度千帆 Team · Chat",
            "https://api.baiduqianfan.ai/v2/tokenplan/team"
        );
        chat!(
            27,
            "tencent-chat",
            "腾讯 TokenHub · Chat",
            "https://api.lkeap.cloud.tencent.com/plan/v3"
        );
        ctx.shutdown()
            .await
            .map_err(|err| anyhow::anyhow!("{err}"))?;
        Ok(pages)
    })
}
