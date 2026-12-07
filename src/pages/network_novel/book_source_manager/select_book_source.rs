use crate::app::navigation::UseAppNavigate;
use crate::components::{ActionBar, ActionButton};
use crossterm::event::{Event, KeyCode, KeyEventKind};
use parse_book_source::BookSource;
use ratatui::{
    layout::{Constraint, Layout},
    text::{Line, Span},
    widgets::{Block, Padding, Widget, WidgetRef},
};
use ratatui_kit::prelude::*;
use tui_widget_list::ListState;

use crate::{
    book_source::BookSourceCache,
    components::{ConfirmModal, list_select::ListSelect},
    theme::AppChromeTheme,
};

pub struct BookSourceListItem {
    pub book_source: BookSource,
    pub selected: bool,
    pub hovered: bool,
    pub has_saved_session: bool,
    pub theme: AppChromeTheme,
}

impl WidgetRef for BookSourceListItem {
    fn render_ref(&self, area: ratatui::prelude::Rect, buf: &mut ratatui::prelude::Buffer) {
        let item = &self.book_source;

        let block = if self.selected {
            Block::bordered()
                .padding(Padding::horizontal(2))
                .style(self.theme.selected)
        } else if self.hovered {
            Block::bordered()
                .padding(Padding::horizontal(2))
                .style(self.theme.highlight)
        } else {
            Block::bordered().padding(Padding::horizontal(2))
        };

        let text_style = if self.selected {
            self.theme.text.patch(self.theme.selected)
        } else if self.hovered {
            self.theme.text.patch(self.theme.highlight)
        } else {
            self.theme.text
        };

        let inner_area = block.inner(area);
        let [top, bottom] =
            Layout::vertical([Constraint::Length(1), Constraint::Length(1)]).areas(inner_area);
        block.render(area, buf);

        let [bottom_left, bottom_right] =
            Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)])
                .areas(bottom);

        let mut name_spans = vec![Span::styled(item.name.clone(), text_style)];
        if self.has_saved_session {
            name_spans.push(Span::styled(
                "  已保存会话 · L 重新登录",
                self.theme.meta_label.patch(text_style),
            ));
        } else if item.has_login() {
            name_spans.push(Span::styled(
                "  可登录(L)",
                self.theme.meta_label.patch(text_style),
            ));
        }
        Line::from(name_spans).centered().render(top, buf);

        Line::from(format!("网址: {}", item.url))
            .style(self.theme.text.patch(text_style))
            .left_aligned()
            .render(bottom_left, buf);

        Line::from(format!("分组: {}", item.group))
            .style(self.theme.meta_label.patch(text_style))
            .right_aligned()
            .render(bottom_right, buf);
    }
}

#[derive(Default, Props)]
pub struct SelectBookSourceProps {
    pub is_editing: bool,
}

#[component]
pub fn SelectBookSource(
    props: &SelectBookSourceProps,
    mut hooks: Hooks,
) -> impl Into<AnyElement<'static>> {
    let book_source_cache = *hooks.use_context::<State<Option<BookSourceCache>>>();
    let mut navigate = hooks.use_app_navigate();
    let theme = hooks.use_component_theme::<AppChromeTheme>();
    // 默认选中第 0 项:ListState::default() 的 selected 为 None,会导致刚进页面(未按 j/k 前)
    // 没有任何选中项,Enter/L/D 全部静默无反应。给个初始选中,既有可见光标也让快捷键即时可用。
    let state = hooks.use_state(|| {
        let mut s = ListState::default();
        s.selected = Some(0);
        s
    });
    let mut delete_modal_open = hooks.use_state(|| false);

    let book_sources = book_source_cache
        .read()
        .as_ref()
        .map(|c| c.book_sources.clone())
        .unwrap_or_default();

    let saved_sessions: Vec<bool> = book_sources
        .iter()
        .map(|s| s.has_login() && crate::login::has_saved_session(&s.url))
        .collect();

    let book_sources_keys = book_sources.clone();
    let selected_source = state
        .read()
        .selected
        .and_then(|i| book_sources.get(i))
        .cloned();
    let can_login = selected_source.as_ref().is_some_and(|src| src.has_login());
    let login_label = if state
        .read()
        .selected
        .and_then(|i| saved_sessions.get(i))
        .copied()
        .unwrap_or(false)
    {
        "重新登录"
    } else {
        "登录书源"
    };
    let login = move || {
        let selected = state.read().selected;
        if let Some(src) = selected
            .and_then(|i| book_sources_keys.get(i))
            .cloned()
            .filter(|src| src.has_login())
        {
            navigate.push_with_state("/book-source-login", src);
        }
    };
    let login = std::sync::Arc::new(std::sync::Mutex::new(login));
    let login_keys = login.clone();
    let is_editing = props.is_editing;
    hooks.use_event_handler(EventScope::Current, EventPriority::Normal, move |event| {
        let Event::Key(key) = event else {
            return EventResult::Ignored;
        };
        if key.kind != KeyEventKind::Press || !is_editing {
            return EventResult::Ignored;
        }
        match key.code {
            KeyCode::Char('d') | KeyCode::Char('D') => {
                if state.read().selected.is_some() && !delete_modal_open.get() {
                    delete_modal_open.set(true);
                } else {
                    delete_modal_open.set(false);
                }
                EventResult::Consumed
            }
            KeyCode::Char('l') | KeyCode::Char('L') if !delete_modal_open.get() => {
                login_keys.lock().unwrap_or_else(|e| e.into_inner())();
                EventResult::Consumed
            }
            _ => EventResult::Ignored,
        }
    });

    element!(View {
        ActionBar(menu: "书源") {
            ActionButton(label: login_label, shortcut: "L", disabled: !can_login || !props.is_editing || delete_modal_open.get(), on_press: move |_| login.lock().unwrap_or_else(|e| e.into_inner())())
            ActionButton(label: "删除书源", shortcut: "D", disabled: selected_source.is_none() || !props.is_editing, on_press: move |_| delete_modal_open.set(true))
        }
        ListSelect<BookSource>(
            items: book_sources.clone(),
            state: state,
            on_select:move |book_source: BookSource| {
                navigate.push_with_state(
                    "/select-books",
                    book_source,
                );
            },
            is_editing: !delete_modal_open.get() && props.is_editing,
            empty_message: "暂无书源，请先导入书源",
            top_title: Line::from("选择书源 (回车确认)").style(theme.title).centered(),
            render_item:{
                move |context: &VirtualItemContext| {
                    let item = &book_sources[context.index];
                    (BookSourceListItem{
                        book_source: item.clone(),
                        selected: context.is_selected,
                        hovered: context.is_hovered,
                        has_saved_session: saved_sessions[context.index],
                        theme,
                    }.into(), 5)
                }
            }
        )
        ConfirmModal(
            title: "警告",
            content: "确认删除该书源吗？",
            open: delete_modal_open.get() && props.is_editing,
            on_confirm:move |_| {
                let selected= state.read().selected;
                if let Some(index) = selected
                    && let Some(book_source_cache) = book_source_cache.write().as_mut()
                        && index < book_source_cache.book_sources.len() {
                            book_source_cache.book_sources.remove(index);
                            state.write().select(Some(index.saturating_sub(1)));
                        }
                delete_modal_open.set(false);
            },
            on_cancel:move |_| {
                delete_modal_open.set(false);
            }
        )
    })
}
