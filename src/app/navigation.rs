use ratatui_kit::prelude::*;

pub const HISTORY_LENGTH: usize = 10;
static TRAIL: Atom<Trail> = Atom::new(Trail::default);

/// Labels mirror the framework history; route state remains owned by the router.
#[derive(Clone)]
pub struct Trail {
    paths: Vec<String>,
    current: usize,
}

impl Default for Trail {
    fn default() -> Self {
        Self {
            paths: vec!["/home".into()],
            current: 0,
        }
    }
}

impl Trail {
    fn push(&mut self, path: &str) {
        if self.paths.len() >= HISTORY_LENGTH {
            self.paths.remove(0);
            self.current = self.current.saturating_sub(1);
        }
        self.current += 1;
        self.paths.truncate(self.current);
        self.paths.push(path.into());
    }

    fn go(&mut self, delta: i32) {
        let next = self.current as i64 + i64::from(delta);
        if next >= 0 && (next as usize) < self.paths.len() {
            self.current = next as usize;
        }
    }

    pub fn back_label(&self) -> Option<&'static str> {
        self.current
            .checked_sub(1)
            .map(|i| page_label(&self.paths[i]))
    }

    pub fn forward_label(&self) -> Option<&'static str> {
        self.paths.get(self.current + 1).map(|p| page_label(p))
    }

    /// 当前实际所在路径。根页面是 `/home`;Esc 兜底据此判断是否还能返回。
    pub fn current_path(&self) -> &str {
        self.paths
            .get(self.current)
            .map(String::as_str)
            .unwrap_or("/")
    }

    /// 是否还有上一页可退。仅看轨迹,不排除根页面。
    pub fn can_go_back(&self) -> bool {
        self.current > 0
    }
}

pub fn page_label(path: &str) -> &'static str {
    match path {
        "/home" => "首页",
        "/select-file" => "本地小说",
        "/local-novel" | "/network-novel" => "阅读",
        "/book-source" => "书源",
        "/select-books" => "书籍列表",
        "/book-detail" => "小说详情",
        "/select-history" => "历史记录",
        "/book-source-login" => "书源登录",
        "/settings" => "全局设置",
        "/theme-setting" => "外观与主题",
        _ => "上一页",
    }
}

#[derive(Clone, Copy)]
pub struct AppNavigate {
    router: Navigate,
    trail: AtomState<Trail>,
}

impl AppNavigate {
    pub fn push(&mut self, path: &str) {
        self.trail.write().push(path);
        self.router.push(path);
    }

    pub fn push_with_state<T: Send + Sync + 'static>(&mut self, path: &str, state: T) {
        self.trail.write().push(path);
        self.router.push_with_state(path, state);
    }

    pub fn replace_with_state<T: Send + Sync + 'static>(&mut self, path: &str, state: T) {
        let mut trail = self.trail.write();
        let current = trail.current;
        trail.paths[current] = path.into();
        trail.paths.truncate(current + 1);
        self.router.replace_with_state(path, state);
    }

    pub fn go(&mut self, delta: i32) {
        self.trail.write().go(delta);
        self.router.go(delta);
    }
}

pub trait UseAppNavigate {
    fn use_app_navigate(&mut self) -> AppNavigate;
}

impl UseAppNavigate for Hooks<'_, '_> {
    fn use_app_navigate(&mut self) -> AppNavigate {
        AppNavigate {
            router: self.use_navigate(),
            trail: self.use_atom(&TRAIL),
        }
    }
}

pub fn use_trail(hooks: &mut Hooks) -> AtomState<Trail> {
    hooks.use_atom(&TRAIL)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn branch_after_back_discards_forward_destination() {
        let mut trail = Trail::default();
        trail.push("/select-history");
        trail.push("/local-novel");
        assert_eq!(trail.back_label(), Some("历史记录"));
        trail.go(-1);
        assert_eq!(trail.forward_label(), Some("阅读"));
        trail.push("/book-source");
        assert_eq!(trail.forward_label(), None);
        assert_eq!(trail.back_label(), Some("历史记录"));
    }

    #[test]
    fn current_path_and_can_go_back_track_root() {
        let mut trail = Trail::default();
        assert_eq!(trail.current_path(), "/home");
        assert!(!trail.can_go_back());

        trail.push("/select-history");
        assert_eq!(trail.current_path(), "/select-history");
        assert!(trail.can_go_back());

        trail.go(-1);
        assert_eq!(trail.current_path(), "/home");
        assert!(!trail.can_go_back());
    }

    #[test]
    fn history_capacity_and_boundaries_match_router() {
        let mut trail = Trail::default();
        for _ in 0..25 {
            trail.push("/select-file");
        }
        assert_eq!(trail.paths.len(), HISTORY_LENGTH);
        trail.go(-9);
        assert_eq!(trail.back_label(), None);
        trail.go(-1);
        assert_eq!(trail.current, 0);
        trail.push("/local-novel");
        assert_eq!(trail.back_label(), Some("本地小说"));
        assert_eq!(trail.forward_label(), None);
    }
}
