//! 书源登录动作(9.x / 12.1):脚本登录、浏览器登录。
//!
//! 登录动作准备新的书源会话，由登录页确认后落盘。

use crate::cache::{load_source_state, source_state_path};
use anyhow::anyhow;
use parse_book_source::{
    BookSource, BrowserFetcher, BrowserOptions, Fetcher, LoginCriteria, LoginOutcome, LoginSignal,
    ReqwestFetcher,
};
use parse_book_source::{cookie::registrable_domain, state::SourceState};
use std::collections::BTreeMap;
use std::sync::Arc;

// 「是否需要登录」的判定即 `BookSource::has_login`(loginUrl/loginUi 任一非空),
// 不再做 app 侧同名包装,避免两个 crate 各持一套口径漂移。

/// 该书源应走**脚本登录**(`loginUrl` 是 `@js:`/`<js>` 脚本)还是**浏览器登录**(普通 URL)。
pub fn is_script_login(source: &BookSource) -> bool {
    source.get_login_js().is_some()
}

/// 本地是否存有未被 TTL 清理的会话。
pub fn has_saved_session(source_url: &str) -> bool {
    has_session(&load_source_state(source_url))
}

fn has_session(state: &SourceState) -> bool {
    !state.cookies.is_empty() || !state.login_header.is_empty()
}

/// 把 loginUi 收集到的字段值拼成 loginInfo 的明文 JSON 对象串(供 `login()` 脚本 `getLoginInfo` 读取)。
pub fn login_info_json(fields: &[(String, String)]) -> String {
    let map: BTreeMap<&str, &str> = fields
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    serde_json::to_string(&map).unwrap_or_else(|_| "{}".into())
}

/// 在 blocking 线程执行登录脚本，返回新的书源会话。
pub async fn script_login(
    mut source: BookSource,
    login_info: Option<String>,
) -> crate::Result<SourceState> {
    let login_js = source
        .get_login_js()
        .ok_or_else(|| anyhow!("该书源 loginUrl 不是登录脚本(@js:/<js>),应走浏览器登录"))?
        .to_string();
    // 登录脚本的每次网络调用必须有界:reqwest 默认**无超时**,书源未配 http.timeout 时
    // 注入 30s 默认——否则挂起不响应的登录端点会让 spawn_blocking 里的 block_on 无限阻塞
    //(登录页只能 Esc 放弃等待,挂死线程会泄漏到进程退出,故必须由超时兜底)。
    if source.http.timeout.is_none() {
        source.http.timeout = Some(30_000);
    }
    let url = source.url.clone();
    let mut state = SourceState::load(&source_state_path(&url)?);
    state.purge_if_expired();
    // 无表单的登录脚本仍可读取已保存的账号资料，网络请求从空会话开始。
    state.cookies.clear();
    state.login_header.clear();
    state.expire_at = None;
    if let Some(plain) = login_info {
        state
            .set_login_info(&plain)
            .map_err(|e| anyhow!("凭据加密失败: {e}"))?;
    }
    let fetcher: Arc<dyn Fetcher> =
        Arc::new(ReqwestFetcher::new(&source).map_err(|e| anyhow!("构建取页器失败: {e}"))?);
    let (new_state, _dirty) = tokio::task::spawn_blocking(move || {
        parse_book_source::host::run_login(&login_js, &url, state, fetcher)
    })
    .await
    .map_err(|e| anyhow!("登录任务异常: {e}"))?
    .map_err(|e| anyhow!("登录脚本执行失败: {e}"))?;
    if !has_session(&new_state) {
        return Err(anyhow!("登录脚本未生成会话凭证").into());
    }
    Ok(new_state)
}

/// 打开网页让用户手动登录，并提取 Cookie 和 localStorage 中的 token。
pub async fn browser_login(source: BookSource, signal: LoginSignal) -> crate::Result<SourceState> {
    let target = source.login_url.trim();
    if target.is_empty() {
        return Err(anyhow!("该书源未配置 loginUrl,无法浏览器登录").into());
    }
    let options = BrowserOptions {
        profile_dir: crate::paths::AppPaths::user_default()?.browser_profile(),
        ..BrowserOptions::default()
    };
    let browser = BrowserFetcher::detect(options)
        .ok_or_else(|| anyhow!("未探测到系统浏览器(Chrome/Edge/Brave/…),无法浏览器登录"))?;
    let criteria = LoginCriteria::default();
    let outcome = browser
        .login(target, &criteria, &signal)
        .await
        .map_err(|e| anyhow!("浏览器登录失败/取消: {e}"))?;

    let state = SourceState::load(&source_state_path(&source.url)?);
    browser_session(state, &source.url, target, outcome)
}

fn browser_session(
    mut state: SourceState,
    source_url: &str,
    target: &str,
    outcome: LoginOutcome,
) -> crate::Result<SourceState> {
    // 域过滤:登录页常嵌第三方 SSO/验证码 iframe,共享 browser-profile 里还残留其它站点会话,
    // 只保留与登录流相关的注册域(loginUrl / 书源自身 / 登录后最终 URL,后者覆盖重定向式 SSO),
    // 避免无关第三方 cookie 进入该书源状态、被书源脚本经 net.getCookie 读取外泄。
    let allowed = [
        registrable_domain(target),
        registrable_domain(source_url),
        registrable_domain(&outcome.url),
    ];
    state.clear_login();
    state.cookies = outcome.cookies_by_registrable_domain();
    state.cookies.retain(|domain, _| allowed.contains(domain));
    // localStorage 里的 JWT(常见键名)→ loginHeader 的 `Authorization: Bearer`。
    if let Some(tok) = ["access_token", "token", "authorization", "jwt"]
        .iter()
        .find_map(|k| {
            outcome
                .local_storage
                .get(*k)
                .filter(|token| !token.is_empty())
        })
    {
        let bearer = if tok.starts_with("Bearer ") {
            tok.clone()
        } else {
            format!("Bearer {tok}")
        };
        state.login_header.insert("Authorization".into(), bearer);
    }
    if !has_session(&state) {
        return Err(anyhow!("浏览器未返回此书源的会话凭证，请登录后重试").into());
    }
    Ok(state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use parse_book_source::BrowserCookie;

    fn cookie(domain: &str, name: &str, value: &str) -> BrowserCookie {
        BrowserCookie {
            domain: domain.into(),
            name: name.into(),
            value: value.into(),
        }
    }

    #[test]
    fn browser_session_replaces_old_credentials_and_preserves_source_data() {
        let source = "https://reader.example.com";
        let state = SourceState {
            cookies: BTreeMap::from([("example.com".into(), "old_cookie=stale".into())]),
            login_header: BTreeMap::from([("Authorization".into(), "Bearer stale".into())]),
            expire_at: Some(42),
            kv: BTreeMap::from([("key".into(), "value".into())]),
            variable: "custom".into(),
            ..Default::default()
        };
        let outcome = LoginOutcome {
            url: source.into(),
            cookies: vec![
                cookie(".reader.example.com", "session", "fresh"),
                cookie("unrelated.org", "session", "other"),
            ],
            ..Default::default()
        };

        let updated = browser_session(state, source, source, outcome).unwrap();

        assert_eq!(
            updated.cookies,
            BTreeMap::from([("example.com".into(), "session=fresh".into())]),
        );
        assert!(updated.login_header.is_empty());
        assert_eq!(updated.expire_at, None);
        assert_eq!(updated.kv["key"], "value");
        assert_eq!(updated.variable, "custom");
    }

    #[test]
    fn browser_session_rejects_outcome_with_only_unrelated_cookies() {
        let source = "https://reader.example.com";
        let outcome = LoginOutcome {
            url: source.into(),
            cookies: vec![cookie("unrelated.org", "session", "other")],
            ..Default::default()
        };

        assert!(browser_session(SourceState::default(), source, source, outcome).is_err());
    }
}
