//! The + in the desk's tab row (D47): one menu for a new terminal and for
//! starting an agent. It only draws and forwards; `Hq` starts things.

use super::{Root, dialogs::Who};
use crate::theme::{self, FONT_MONO, FONT_TERM_UI};
use codes_hq_model::{
    Outfit,
    office::{MAX_AGENTS_PER_DESK, MAX_TERMINALS_PER_DESK},
};
use gpui::{
    Anchor, AnyElement, Context, Div, ElementId, KeyDownEvent, MouseButton, Stateful, Window, anchored, deferred, div, prelude::*, px, rgb,
};

/// An account you can start, as the empty desk's cards and the + menu show it.
pub(super) struct Choice {
    pub key: String,
    pub label: String,
    pub outfit: Outfit,
    pub avatar: &'static str,
}

/// A row of the menu. A muted one (a limit is reached) can't be clicked.
fn item(id: impl Into<ElementId>, ok: bool) -> Stateful<Div> {
    let p = theme::pal();
    div()
        .id(id.into())
        .h(px(34.))
        .px(px(10.))
        .flex()
        .items_center()
        .gap(px(10.))
        .rounded(px(6.))
        .text_color(rgb(if ok { p.term_text } else { p.term_muted }))
        .when(ok, |d| d.cursor_pointer().hover(|s| s.bg(rgb(p.term_panel))))
}

/// The dim words at a row's right end: its key, or why it's off.
fn hint(text: impl Into<gpui::SharedString>) -> Div {
    div().ml_auto().pl(px(16.)).flex_none().text_size(px(12.)).text_color(rgb(theme::pal().term_muted)).child(text.into())
}

impl Root {
    /// The accounts turned on in Settings › Agents (E6), `claude` first.
    /// Another program says so in its label: "OpenCode · Work".
    pub(super) fn choices(&self, desk: usize, cx: &Context<Self>) -> Vec<Choice> {
        let hq = self.hq.read(cx);
        // OpenCode's own character on its card (D42), the desk's avatar elsewhere.
        let own = hq.office.desks.get(desk).and_then(|d| d.avatars.first().copied().flatten());
        let mut list: Vec<Choice> = hq
            .config
            .enabled_accounts()
            .map(|(k, a)| Choice {
                key: k.clone(),
                label: if a.program.is_claude() || a.label == a.program.label() { a.label.clone() } else { format!("{} \u{b7} {}", a.program.label(), a.label) },
                outfit: hq.config.outfit(k),
                avatar: hq.avatar_for(None, own, k).sprite_name(),
            })
            .collect();
        list.sort_by_key(|c| (c.key != "claude", c.key.clone()));
        list
    }

    /// The desk whose + menu is on screen. It belongs to one desk's tab row:
    /// another desk, or one whose row is gone, has no open menu.
    fn new_menu_desk(&self, cx: &Context<Self>) -> Option<usize> {
        let hq = self.hq.read(cx);
        let desk = self.new_menu.filter(|d| hq.selected == Some(*d))?;
        let d = hq.office.desks.get(desk)?;
        (!(d.agents.is_empty() && d.terminals.is_empty()) && !hq.is_missing(desk)).then_some(desk)
    }

    fn start_from_menu(&mut self, desk: usize, account: String, window: &mut Window, cx: &mut Context<Self>) {
        self.new_menu = None;
        self.hq.update(cx, |hq, cx| hq.start(desk, account, cx));
        self.focus_terminal(window, cx);
        cx.notify();
    }

    /// Keys while the menu is open: 1 to 9 start that account, Esc closes.
    /// True when the menu took the key, so the terminal never sees it.
    pub(super) fn new_menu_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(desk) = self.new_menu_desk(cx) else { return false };
        let m = &ev.keystroke.modifiers;
        if m.control && m.shift {
            // One of the app's shortcuts: the menu closes and it goes on.
            self.new_menu = None;
            cx.notify();
            return false;
        }
        if m.control || m.alt || m.platform {
            return true;
        }
        if ev.keystroke.key == "escape" {
            self.new_menu = None;
            cx.notify();
        } else if let Some(i) = ev.keystroke.key.parse::<usize>().ok().and_then(|n| n.checked_sub(1)) {
            let room = self.hq.read(cx).office.desks[desk].agents.len() < MAX_AGENTS_PER_DESK;
            if let Some(c) = self.choices(desk, cx).into_iter().nth(i).filter(|_| room) {
                self.start_from_menu(desk, c.key, window, cx);
            }
        }
        true
    }

    /// The + button and, while open, its menu.
    pub(super) fn new_button(&self, desk: usize, cx: &mut Context<Self>) -> AnyElement {
        let open = self.new_menu_desk(cx) == Some(desk);
        let menu = open.then(|| self.new_menu_card(desk, cx));
        div()
            .relative()
            .flex_none()
            .child(
                super::terminals::tab_chip("new".into(), open)
                    // On press, not click: a press while it's open already
                    // closed it (`on_mouse_down_out`), so it mustn't open again.
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            if open {
                                return;
                            }
                            this.new_menu = Some(desk);
                            this.hq.update(cx, |hq, cx| {
                                if let Some(folder) = hq.office.desks.get(desk).map(|d| d.path.clone()) {
                                    hq.check_git(folder, cx);
                                }
                            });
                            cx.notify();
                        }),
                    )
                    .child(div().text_size(px(18.)).child("+")),
            )
            .when_some(menu, |d, menu| {
                // Hangs from the button's right corner, kept inside the window.
                let hung = anchored().anchor(Anchor::TopRight).snap_to_window_with_margin(px(8.)).child(menu);
                d.child(div().absolute().top(px(34.)).right(px(0.)).child(deferred(hung).with_priority(1)))
            })
            .into_any_element()
    }

    fn new_menu_card(&self, desk: usize, cx: &mut Context<Self>) -> Div {
        let p = theme::pal();
        let (agents, terminals, own_copy, is_git, accent) = {
            let hq = self.hq.read(cx);
            let d = &hq.office.desks[desk];
            (d.agents.len(), d.terminals.len(), hq.own_copy, hq.git.get(&d.path).copied(), hq.accent(desk))
        };
        let accent = if agents > 0 { theme::partner_accent(accent) } else { accent };
        let (seat, shell) = (agents < MAX_AGENTS_PER_DESK, terminals < MAX_TERMINALS_PER_DESK);
        let rule = || div().h(px(1.)).my(px(4.)).bg(rgb(p.term_border));
        let mut card = div()
            .w(px(300.))
            .p(px(6.))
            .rounded(px(10.))
            .border_1()
            .border_color(rgb(p.term_border))
            .bg(rgb(p.term_bg))
            .shadow_lg()
            // The terminal is under it: clicks stay here.
            .occlude()
            .flex()
            .flex_col()
            .font_family(FONT_TERM_UI)
            .text_size(px(13.))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.new_menu = None;
                cx.notify();
            }))
            .child(
                item("new-terminal", shell)
                    .child(div().w(px(20.)).font_family(FONT_MONO).text_size(px(12.)).text_color(rgb(p.term_muted)).child(">_"))
                    .child("Terminal")
                    .child(hint(if shell { "Ctrl ⇧ T".to_string() } else { format!("{MAX_TERMINALS_PER_DESK} at most") }))
                    .when(shell, |d| {
                        d.on_click(cx.listener(|this, _, window, cx| {
                            this.new_menu = None;
                            this.open_shell(window, cx);
                            cx.notify();
                        }))
                    }),
            )
            .child(
                div()
                    .px(px(10.))
                    .pt(px(8.))
                    .pb(px(4.))
                    .flex()
                    .text_size(px(12.))
                    .text_color(rgb(p.term_muted))
                    .child("Start an agent")
                    .when(!seat, |d| d.child(hint(format!("{MAX_AGENTS_PER_DESK} at most")))),
            );
        for (i, c) in self.choices(desk, cx).into_iter().enumerate() {
            let face = self.character(Who(c.avatar, c.outfit.sprite(), "idle", accent), 20., None, cx);
            let key = c.key.clone();
            card = card.child(
                item(("new-agent", i), seat)
                    .child(face)
                    .child(div().flex_none().child(c.key))
                    .child(div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().text_color(rgb(p.term_muted)).child(c.label))
                    .when(seat && i < 9, |d| d.child(hint((i + 1).to_string())))
                    .when(seat, |d| d.on_click(cx.listener(move |this, _, window, cx| this.start_from_menu(desk, key.clone(), window, cx)))),
            );
        }
        // The first agent works in the desk folder; the next ones can have
        // their own copy, a git worktree (SPEC §8).
        if agents > 0 && seat {
            let can = is_git != Some(false);
            let on = own_copy && can;
            let switch = div()
                .ml_auto()
                .flex_none()
                .w(px(30.))
                .h(px(16.))
                .p(px(2.))
                .rounded_full()
                .flex()
                .when(on, |d| d.justify_end())
                .bg(rgb(if on { 0xA98BFF } else { p.term_border }))
                .child(div().size(px(12.)).rounded_full().bg(rgb(p.term_bg)));
            card = card.child(rule()).child(
                item("own-copy", can)
                    .child("New worktree")
                    .map(|d| if can { d.child(switch) } else { d.child(hint("not a git repository")) })
                    .when(can, |d| {
                        d.on_click(cx.listener(|this, _, _, cx| {
                            this.hq.update(cx, |hq, cx| {
                                hq.own_copy = !hq.own_copy;
                                cx.notify();
                            })
                        }))
                    }),
            );
        }
        card
    }
}
