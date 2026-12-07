//! per-source 登录态(`SourceState`)的 app 侧持久化(`~/.trnovel/data/source-state/{url_md5}.json`)。
//!
//! 库(`parse-book-source`)的 [`SourceState`] 不硬编码 `~/.novel` 路径,保持纯净;
//! 这里管理路径、加载时的 TTL 清理和原子写回。
//! 登录态(loginHeader / cookies / 加密 loginInfo)由本模块管理,经 `build_engine` 注入每个引擎。

use crate::{Result, utils::get_md5_string};
use parse_book_source::state::SourceState;
use std::{
    fs,
    path::{Path, PathBuf},
};

/// 某书源登录态文件路径(`~/.trnovel/data/source-state/{url_md5}.json`)。
/// 纯路径计算，建目录由保存方负责。
pub fn source_state_path(source_url: &str) -> Result<PathBuf> {
    Ok(crate::paths::AppPaths::user_default()?
        .source_state()
        .join(get_md5_string(source_url))
        .with_extension("json"))
}

/// 加载书源登录态;若已过期(TTL)则清登录态并落盘,返回清理后的状态。
/// 文件缺失/损坏返回默认空状态(库侧 [`SourceState::load`] 已容错)。
pub fn load_source_state(source_url: &str) -> SourceState {
    let Ok(path) = source_state_path(source_url) else {
        return SourceState::default();
    };
    let mut state = SourceState::load(&path);
    if state.purge_if_expired() {
        let _ = save_at(&path, &state);
    }
    state
}

/// 保存书源登录态(0600 落盘,保护明文 loginHeader/cookie 与加密 loginInfo)。
pub fn save_source_state(source_url: &str, state: &SourceState) -> Result<()> {
    save_at(&source_state_path(source_url)?, state)
}

fn save_at(path: &Path, state: &SourceState) -> Result<()> {
    let parent = path.parent().ok_or("书源登录态路径缺少父目录")?;
    fs::create_dir_all(parent)?;
    // 序列化或写入失败时保留原文件。临时文件默认仅对当前用户可读写。
    let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
    serde_json::to_writer_pretty(temporary.as_file_mut(), state)?;
    temporary.as_file().sync_all()?;
    temporary.persist(path).map_err(|e| e.error)?;
    Ok(())
}
