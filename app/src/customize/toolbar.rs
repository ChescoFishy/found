//! The toolbar: what is in it, how it is drawn, and changing it by dragging.
use super::*;
use context::Choices;
use theme::look;
use view::tip;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(super) enum Tool {
    /// Back and forward, as one.
    Navigation,
    /// Icons, list and columns, as one.
    Modes,
    Command(String),
    /// Opens a menu of commands.
    Menu(String),
    Share,
    Folder(PathBuf),
    Search,
    Space,
    Flexible,
}
use Tool::*;
/// Command, symbol, symbol while it is on, and a label if the name is long.
/// In the order they are offered.
const COMMANDS: &[(&str, &str, &str, &str)] = &[
    ("Enclosing Folder", "arrow.up", "", ""),
    ("Go to Folder", "arrow.right.circle", "", ""),
    ("Command Palette", "command", "", "Commands"),
    ("New Tab", "rectangle.stack.badge.plus", "", ""),
    ("New Window", "macwindow.badge.plus", "", ""),
    (
        "Two Panes",
        "rectangle.split.2x1",
        "rectangle.split.2x1.fill",
        "",
    ),
    ("Get Info", "sidebar.trailing", "", "Info"),
    (
        "Show Hidden Files",
        "square.dashed",
        "square.dashed.inset.filled",
        "Hidden Files",
    ),
    (
        "Show Folder Sizes",
        "chart.pie",
        "chart.pie.fill",
        "Folder Sizes",
    ),
    ("Folders First", "folder", "folder.fill", ""),
    ("View Options", "slider.horizontal.3", "", ""),
    ("Smaller Icons", "minus.magnifyingglass", "", ""),
    ("Larger Icons", "plus.magnifyingglass", "", ""),
    ("New Folder", "folder.badge.plus", "", ""),
    ("New File", "doc.badge.plus", "", ""),
    ("Cut", "scissors", "", ""),
    ("Copy", "doc.on.doc", "", ""),
    ("Paste", "doc.on.clipboard", "", ""),
    (
        "Move Item Here",
        "arrow.right.doc.on.clipboard",
        "",
        "Move Here",
    ),
    ("Copy Path", "link", "", ""),
    ("Open in New Tab", "arrow.up.forward.square", "", ""),
    ("Quick Look", "eye", "", ""),
    ("Rename", "pencil", "", ""),
    ("Duplicate", "plus.square.on.square", "", ""),
    ("Compress", "archivebox", "", ""),
    ("Add to Sidebar", "star", "", ""),
    ("Open in Terminal", "terminal", "", "Terminal"),
    ("Run", "play", "", ""),
    ("Build", "hammer", "", ""),
    ("Move to Trash", "trash", "", "Trash"),
    ("Empty Trash", "trash.slash", "", ""),
    ("Undo", "arrow.uturn.backward", "", ""),
    ("Redo", "arrow.uturn.forward", "", ""),
];
const MENUS: &[(&str, &str)] = &[
    ("Sort By", "arrow.up.arrow.down"),
    ("Tags", "tag"),
    ("Shelf", "tray.full"),
    ("Other Pane", "arrow.left.arrow.right"),
];
// Keep the three saved presentation values, including an explicit Icon Only.
const AUTOMATIC: u8 = 3;
const PRESENTATIONS: [(u8, &str); 4] = [
    (AUTOMATIC, "Automatic"),
    (1, "Icon and Text"),
    (0, "Icon Only"),
    (2, "Text Only"),
];
const MODES: [(&str, &str, &str); 3] = [
    ("as Icons", "square.grid.2x2", "Icons"),
    ("as List", "list.bullet", "List"),
    ("as Columns", "rectangle.split.3x1", "Columns"),
];
type Entry = &'static (&'static str, &'static str, &'static str, &'static str);
fn command(name: &str) -> Option<Entry> {
    COMMANDS.iter().find(|c| c.0 == name)
}
pub(super) fn command_symbol(name: &str) -> Option<&'static str> {
    let mode = MODES.iter().find(|m| m.0 == name).map(|m| m.1);
    command(name).map(|c| c.1).or(mode)
}
fn menu(name: &str) -> Option<&'static (&'static str, &'static str)> {
    MENUS.iter().find(|m| m.0 == name)
}
impl Tool {
    /// What it is called where there is room for it.
    fn title(&self) -> String {
        match self {
            Navigation => tr("Back/Forward"),
            Modes => tr("View"),
            Command(c) | Menu(c) => tr(c),
            Share => tr("Share"),
            Folder(p) => paths::shown(p),
            Search => tr("Search"),
            Space => tr("Space"),
            Flexible => tr("Flexible Space"),
        }
    }
    fn label(&self) -> String {
        match self {
            Command(c) => match command(c) {
                Some((_, _, _, label)) if !label.is_empty() => tr(label),
                _ => tr(c),
            },
            tool => tool.title(),
        }
    }
    fn symbol(&self) -> String {
        match self {
            Navigation => "chevron.left".into(),
            Modes => "square.grid.2x2".into(),
            Command(c) => command(c).map_or("questionmark", |c| c.1).into(),
            Menu(c) => menu(c).map_or("questionmark", |m| m.1).into(),
            Share => "square.and.arrow.up".into(),
            Folder(p) => folder_symbol(p),
            Search => "magnifyingglass".into(),
            Space | Flexible => String::new(),
        }
    }
    /// Neighbors of this sort share one plate, as they do in other apps.
    fn joins(&self) -> bool {
        matches!(self, Command(_) | Menu(_) | Share | Folder(_))
    }
    // Explain the two less familiar tools first, without moving buttons.
    fn caption_priority(&self) -> Option<usize> {
        match self {
            Menu(c) if c == "Shelf" => Some(0),
            Command(c) if c == "Two Panes" => Some(0),
            Command(c) if c == "New Folder" => Some(1),
            Command(c) if c == "Get Info" => Some(2),
            _ => None,
        }
    }
    fn repeats(&self) -> bool {
        matches!(self, Space | Flexible)
    }
    fn is_known(&self) -> bool {
        match self {
            Command(c) => command(c).is_some(),
            Menu(c) => menu(c).is_some(),
            Folder(p) => p.is_absolute(),
            _ => true,
        }
    }
}
/// Folders macOS makes have a symbol of their own. Any other shows the first
/// letter of its name, so two shortcuts can be told apart without labels.
fn folder_symbol(path: &Path) -> String {
    if let Some(known) = standard_symbol(path) {
        return known.into();
    }
    let letter = name(path).chars().find(|c| c.is_alphanumeric());
    let letter = letter.map(|c| found_core::name::fold(&c.to_string()));
    let symbol = format!("{}.square", letter.unwrap_or_default());
    if platform::symbol(&symbol, 16., look().ink).is_some() {
        symbol
    } else {
        "folder".into()
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub(super) struct Toolbar {
    #[serde(deserialize_with = "known_only")]
    pub items: Vec<Tool>,
    labels: u8,
    pub hidden: bool,
}
/// Items of another version are left out instead of losing the whole layout.
fn known_only<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Tool>, D::Error> {
    let all = Vec::<serde_json::Value>::deserialize(d)?;
    let tools = all
        .into_iter()
        .filter_map(|v| serde_json::from_value(v).ok());
    Ok(tools.collect())
}
impl Default for Toolbar {
    fn default() -> Self {
        let command = |c: &str| Command(c.into());
        Self {
            items: vec![
                Navigation,
                Flexible,
                Modes,
                command("Two Panes"),
                Menu("Shelf".into()),
                command("New Folder"),
                Search,
                command("Get Info"),
            ],
            labels: AUTOMATIC,
            hidden: false,
        }
    }
}
impl Toolbar {
    pub fn folders(&self) -> impl Iterator<Item = &PathBuf> {
        self.items.iter().filter_map(|tool| match tool {
            Folder(path) => Some(path),
            _ => None,
        })
    }
    pub fn normalize(&mut self) {
        let mut seen = vec![];
        self.items.retain(|tool| {
            let keep = tool.is_known() && (tool.repeats() || !seen.contains(tool));
            seen.push(tool.clone());
            keep
        });
        if self.labels > AUTOMATIC {
            self.labels = 2
        }
    }
    /// Put something in front of the item at `to`, or take it away with none.
    fn drop_at(&mut self, tool: Tool, from: Option<usize>, to: Option<usize>) {
        let from = from.or_else(|| {
            let known = |t: &Tool| *t == tool && !tool.repeats();
            self.items.iter().position(known)
        });
        let from = from.filter(|i| self.items.get(*i) == Some(&tool));
        if let Some(from) = from {
            self.items.remove(from);
        }
        if let Some(to) = to {
            let to = to - usize::from(from.is_some_and(|from| from < to));
            self.items.insert(to.min(self.items.len()), tool)
        }
    }
}
const MIN_SEARCH: f32 = 180.;
const MORE_WIDTH: f32 = 60.;
const MAGNIFIER_WIDTH: f32 = 48.;
/// How many items fit, and how wide the search field can be. Zero means a button.
fn fit(widths: &[f32], search: Option<usize>, room: f32) -> (usize, f32) {
    let all: f32 = widths.iter().sum();
    if search.is_none() || all + MIN_SEARCH <= room {
        let field = if search.is_some() {
            (room - all).clamp(MIN_SEARCH, 220.)
        } else {
            0.
        };
        if all <= room {
            return (widths.len(), field);
        }
    }
    if all + 40. <= room {
        return (widths.len(), 0.);
    }
    // Room for the button that opens a menu of the rest.
    let mut left = room - MORE_WIDTH;
    let fits = widths.iter().enumerate().take_while(|(i, width)| {
        left -= **width + if Some(*i) == search { 40. } else { 0. };
        left >= 0.
    });
    (fits.count(), 0.)
}
#[derive(Clone, Copy)]
struct Placement {
    count: usize,
    search: f32,
    captions: usize,
    // Keep a magnifier beside More even if the field fell into the menu.
    magnifier: bool,
}

fn caption_width(text: f32, menu: bool) -> f32 {
    // Two insets, a fixed symbol slot, and the gap before the label.
    20. + 22. + 4. + text.ceil() + if menu { 14. } else { 0. }
}

fn place(widths: &[f32], search: Option<usize>, mut room: f32, extra: [f32; 3]) -> Placement {
    let minimum = widths.iter().sum::<f32>() + if search.is_some() { MIN_SEARCH } else { 0. };
    let mut captions = 0;
    for (priority, cost) in extra.into_iter().enumerate() {
        if minimum + cost > room {
            break;
        }
        room -= cost;
        if cost > 0. {
            captions = priority + 1;
        }
    }
    let (mut count, field) = fit(widths, search, room);
    let magnifier = search.is_some_and(|at| at >= count) && room >= MORE_WIDTH + MAGNIFIER_WIDTH;
    if magnifier {
        count = fit(widths, search, room - MAGNIFIER_WIDTH).0;
    }
    Placement {
        count,
        search: field,
        captions,
        magnifier,
    }
}

#[derive(Clone)]
struct ToolDrag(Tool, Option<usize>);
impl Render for ToolDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let t = look();
        row()
            .rounded(theme::pill())
            .bg(t.panel)
            .text_color(t.ink)
            .shadow_md()
            .gap(px(6.))
            .px(px(12.))
            .py(px(6.))
            .child(symbol(&self.0.symbol(), 15., t.ink))
            .child(self.0.label())
    }
}

fn shelf_bounds(anchor: Bounds<Pixels>, window_width: Pixels) -> Bounds<Pixels> {
    let width = px(248.).min((window_width - px(16.)).max(anchor.size.width));
    let left = (anchor.center().x - width / 2.)
        .min(window_width - width - px(8.))
        .max(px(8.));
    Bounds::new(point(left, anchor.origin.y), size(width, px(116.)))
}

#[::core::prelude::v1::test]
fn shelf_box_covers_the_button_and_stays_on_screen() {
    for x in [8., 380., 752.] {
        let button = Bounds::new(point(px(x), px(6.)), size(px(40.), px(32.)));
        let area = shelf_bounds(button, px(800.));
        assert!(area.contains(&button.center()));
        assert!(area.contains(&point(button.center().x, px(100.))));
        assert!(area.left() >= px(8.) && area.right() <= px(792.));
    }
}

/// The toolbar glyph beneath the expanding drop box.
#[derive(IntoElement)]
struct ShelfIcon {
    open: bool,
    ink: Rgba,
}

impl RenderOnce for ShelfIcon {
    fn render(self, w: &mut Window, _: &mut App) -> impl IntoElement {
        let open = theme::opening("shelf-icon-open", self.open, w);
        let accent = look().accent;
        let layer = || row().absolute().inset_0().justify_center();
        div()
            .relative()
            .size(px(22.))
            .when(open < 1., |d| {
                d.child(
                    layer()
                        .opacity(1. - open)
                        .child(symbol("tray.full", 16., self.ink)),
                )
            })
            .when(open > 0., |d| {
                d.child(
                    layer()
                        .opacity(open)
                        .child(symbol("tray", 19., accent).relative().top(px(4. * open))),
                )
                .child(
                    layer().opacity(open).child(
                        symbol("arrow.down", 11., accent)
                            .relative()
                            .top(px(-10. + 5. * open)),
                    ),
                )
            })
    }
}

impl Browser {
    fn customizing(&self) -> bool {
        self.panel == "Customize Toolbar"
    }
    /// How high the strip at the top of the window is.
    pub fn top(&self) -> f32 {
        let bar = &self.settings.layout.toolbar;
        let usual = look().toolbar();
        match bar.labels {
            _ if bar.hidden => 38.,
            1 => usual + 14.,
            _ => usual,
        }
    }
    /// Searching has a place of its own when the toolbar has none to give.
    pub fn needs_strip(&self, w: &Window) -> bool {
        let wanted = self.panel == "Find" || self.pane().searching();
        wanted && (self.settings.layout.toolbar.hidden || self.layout_tools(w).search == 0.)
    }
    pub fn tool_hint(&self, cmd: &str, title: String) -> String {
        let key = menu::shortcut(
            match cmd {
                "Go to Folder" => "Go to Folder…",
                "Command Palette" => "Command Palette…",
                "Empty Trash" => "Empty Trash…",
                _ => cmd,
            },
            &self.settings.shortcuts,
        );
        if key.is_empty() {
            title
        } else {
            format!("{title}  {key}")
        }
    }
    /// Stands on the sidebar while there is one, whose color can be far from
    /// the rest of the window.
    pub fn side_button(&self, cx: &mut Cx) -> Div {
        let t = look();
        let raised = t.theme.modern && t.tools == theme::ToolStyle::Tray;
        let beside = self.side_open > 0.5 && !raised;
        let ink = if beside { t.side_ink } else { t.ink };
        let wash = |a: f32| Rgba { a, ..ink };
        let (rest, over) = match (t.tools, beside) {
            (theme::ToolStyle::Tray, _) if raised => (rgba(0), t.hover),
            (theme::ToolStyle::Tray, true) => (wash(0.07), wash(0.16)),
            (theme::ToolStyle::Tray, false) => (t.button, t.pressed),
            (_, true) => (rgba(0), wash(0.1)),
            (_, false) => (rgba(0), t.hover),
        };
        let action = tr(if self.side_open > 0.5 {
            "Hide Sidebar"
        } else {
            "Show Sidebar"
        });
        let button = theme::tool_shape(row())
            .id("toggle-sidebar")
            .role(Role::Button)
            .aria_label(action.clone())
            .size(px(t.tool_height()))
            .flex_shrink_0()
            .justify_center()
            .child(symbol("sidebar.leading", 16., ink))
            .tooltip(tip(self.tool_hint("Toggle Sidebar", action)))
            // A press here is not one on the title bar, which moves the window.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|app, _, w, cx| app.run("Toggle Sidebar", w, cx)))
            .highlight(rest, over, false);
        if t.theme.modern || t.tools != theme::ToolStyle::Tray {
            let plate = self.plate().child(button);
            plate.when(beside && t.tools == theme::ToolStyle::Outline, |d| {
                d.border_color(wash(0.2))
            })
        } else {
            div().child(button)
        }
    }
    fn tool_width(&self, tool: &Tool, w: &Window) -> f32 {
        let labels = self.settings.layout.toolbar.labels;
        let t = look();
        let text = |text: &str, size| bar::text_width(text, size, FontWeight::NORMAL, &t, w);
        let one = t.tool_width();
        // The name below a symbol, with room to the next one.
        let under = |name: &str| (text(name, 10.) + 10.).max(one);
        match tool {
            Space => 16.,
            Flexible | Search => 0.,
            Navigation if labels == 2 => text(&tr("Back"), 13.) + text(&tr("Forward"), 13.) + 40.,
            Navigation if matches!(labels, 0 | AUTOMATIC) && t.capsules() => 73.,
            Navigation if labels == 1 => under(&tr("Back")) + under(&tr("Forward")),
            Navigation => 2. * one,
            Modes if labels == 2 => {
                let all = MODES.iter().map(|m| text(&tr(m.2), 13.) + 20.);
                all.sum()
            }
            Modes if matches!(labels, 0 | AUTOMATIC) && t.capsules() => 172.,
            Modes if labels == 1 => MODES.iter().map(|m| under(&tr(m.2))).sum(),
            Modes => 3. * one,
            tool if labels == 2 => text(&tool.label(), 13.) + 22.,
            tool if labels == 1 => under(&tool.label()),
            _ => one,
        }
    }
    /// How many items there is room for, and the width of the search field.
    fn layout_tools(&self, w: &Window) -> Placement {
        let items = &self.settings.layout.toolbar.items;
        let mut before: Option<&Tool> = None;
        let widths: Vec<_> = items
            .iter()
            .map(|tool| {
                let gap = if before.is_some_and(|b| b.joins()) && tool.joins() {
                    0.
                } else {
                    8.
                };
                before = Some(tool);
                self.tool_width(tool, w) + gap
            })
            .collect();
        let search = items.iter().position(|t| *t == Search);
        let title = self.pane().display_title();
        let title = bar::text_width(&title, 15., FontWeight::SEMIBOLD, &look(), w);
        // Truncate a long title before dropping the last way to find a file.
        let toolbar = self.toolbar_width(w) - 20.;
        let reserve = if search.is_some() {
            MORE_WIDTH + MAGNIFIER_WIDTH
        } else {
            MORE_WIDTH
        };
        let room = toolbar - title.min((toolbar - reserve).clamp(0., 180.));
        let t = look();
        let mut extra = [0.; 3];
        if self.settings.layout.toolbar.labels == AUTOMATIC {
            for tool in items {
                if let Some(priority) = tool.caption_priority() {
                    let text = bar::text_width(&tool.label(), 12., FontWeight::NORMAL, &t, w);
                    extra[priority] +=
                        caption_width(text, matches!(tool, Menu(_))) - t.tool_width();
                }
            }
        }
        let mut layout = place(&widths, search, room, extra);
        let collapsed = look().theme.chrome.glass_tools
            && self.panel != "Find"
            && !self.pane().searching()
            && !self.customizing();
        if collapsed {
            layout.search = 0.;
        }
        layout
    }
    fn toolbar_width(&self, w: &Window) -> f32 {
        f32::from(w.viewport_size().width) - self.side_width() - self.lead(w) - 12.
    }
    /// Where the toolbar can begin: after the sidebar, or the window's buttons.
    fn lead(&self, w: &Window) -> f32 {
        let buttons = if w.is_fullscreen() { 56. } else { 140. };
        (buttons - self.side_width()).max(8.)
    }
    pub fn toolbar(&self, w: &Window, cx: &mut Cx) -> AnyElement {
        let t = look();
        let bar = &self.settings.layout.toolbar;
        let title = div()
            .flex_1()
            .min_w_0()
            .px(px(8.))
            .truncate()
            .text_size(px(15.))
            .font_family(t.theme.family)
            .font_weight(FontWeight::SEMIBOLD)
            .child(self.pane().display_title());
        let line = view::moves_window(row().id("toolbar"), cx)
            .role(Role::Toolbar)
            .aria_label(tr("Toolbar"))
            .h(px(self.top()))
            .flex_shrink_0()
            .pl(px(self.lead(w)))
            .pr(px(if t.theme.chrome.glass_tools { 8. } else { 12. }))
            .gap(px(8.))
            .when(t.theme.chrome.glass_tools && t.dark, |d| {
                d.text_color(rgb(0xE9E9E9))
            })
            .when(t.gradient > 0, |d| d.bg(t.head_fill()))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|app, _, w, cx| {
                    app.leave_field(w, cx);
                    app.toolbar_menu(w, cx)
                }),
            );
        if bar.hidden {
            return line
                .child(title.text_center().text_size(px(13.)))
                .into_any_element();
        }
        let layout = self.layout_tools(w);
        let count = layout.count;
        let mut items = bar.items[..count].iter().enumerate().peekable();
        let mut line = line;
        let mut titled = false;
        if count == 0 || !matches!(bar.items.first(), Some(Navigation)) {
            line = line.child(title.flex_initial());
            titled = true
        }
        while let Some((i, tool)) = items.next() {
            if tool.joins() {
                let mut group = vec![self.tool(i, tool, layout, cx)];
                while let Some((i, tool)) = items.next_if(|(_, tool)| tool.joins()) {
                    group.push(self.tool(i, tool, layout, cx))
                }
                line = line.child(self.plate().children(group))
            } else {
                line = line.child(self.tool(i, tool, layout, cx))
            }
            if !titled {
                // The name of the folder stands after the way back.
                let title = self.pane().display_title();
                titled = true;
                line = line.child(
                    div()
                        .min_w_0()
                        .px(px(4.))
                        .truncate()
                        .text_size(px(15.))
                        .font_family(t.theme.family)
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title),
                )
            }
        }
        if count < bar.items.len() {
            line = line.child(div().flex_1());
            if layout.magnifier && !self.customizing() {
                line = line.child(self.tool(count, &Search, layout, cx));
            }
            line = line.child(
                self.plate().child(
                    self.press("more", tr("More"), "chevron.right.2", true, false, false)
                        .tooltip(tip(tr("More toolbar actions")))
                        .on_click(cx.listener(move |app, _, w, cx| app.rest_menu(count, w, cx))),
                ),
            )
        }
        if self.customizing() {
            line = line
                .drag_over::<ToolDrag>(move |s, _, _, _| s.bg(t.hover))
                .on_drop(cx.listener(|app, d: &ToolDrag, _, cx| {
                    app.layout_edit(cx, |l| {
                        l.toolbar.drop_at(d.0.clone(), d.1, Some(usize::MAX))
                    })
                }))
        }
        line.into_any_element()
    }
    /// What the buttons of one group stand on.
    fn plate(&self) -> Div {
        theme::tool_plate(row().h(px(look().tool_height())).flex_shrink_0())
    }
    /// One button of a group, without what it does.
    fn press(
        &self,
        id: impl Into<ElementId>,
        label: String,
        icon: &str,
        enabled: bool,
        on: bool,
        caption: bool,
    ) -> Stateful<Div> {
        let t = look();
        let labels = match self.settings.layout.toolbar.labels {
            // A collapsed search and the overflow control have a fixed budget.
            2 if icon == "magnifyingglass" || icon == "chevron.right.2" => 0,
            value => value,
        };
        let ink = if labels == 0 || labels == AUTOMATIC {
            t.tool_ink(enabled)
        } else if enabled {
            t.ink
        } else {
            t.faint
        };
        theme::tool_shape(row())
            .id(id)
            .role(Role::Button)
            .aria_label(label.clone())
            .when(!enabled, |d| d.aria_description(tr("Unavailable")))
            .relative()
            .h_full()
            .min_w(px(t.tool_width()))
            .justify_center()
            .text_color(ink)
            .when(on, |d| {
                d.child(theme::emphasize(theme::tool_mark(), "tool-selection"))
            })
            .when(enabled, |d| d.active(|s| s.opacity(0.6)))
            .when_else(
                labels == 2,
                |d| {
                    d.px(px(10.))
                        .text_size(px(13.))
                        .child(div().relative().child(label.clone()))
                },
                |d| {
                    let d = d.when(caption, |d| d.px(px(10.)).gap(px(4.)));
                    if icon == "tray.full" {
                        d.child(ShelfIcon {
                            open: self.shelf_preview.is_some(),
                            ink,
                        })
                    } else {
                        d.child(
                            symbol(icon, 16., ink)
                                .relative()
                                .when(caption, |d| d.w(px(22.))),
                        )
                    }
                },
            )
            .when(caption, |d| {
                d.font_family(t.theme.details)
                    .text_size(px(12.))
                    .whitespace_nowrap()
                    .child(div().relative().child(label.clone()))
                    .when(icon == "tray.full", |d| {
                        d.child(symbol("chevron.down", 9., ink).w(px(10.)))
                    })
            })
            .when(labels == 1, |d| {
                // Below the plate. The button is as wide as its name, so that two
                // of them never touch.
                let wide = div().invisible().h_0().overflow_hidden();
                let wide = wide.px(px(5.)).text_size(px(10.)).whitespace_nowrap();
                d.flex_col()
                    .child(wide.child(label.clone()))
                    .child(
                        div()
                            .absolute()
                            .top(relative(1.))
                            .left_0()
                            .right_0()
                            .text_center()
                            .text_size(px(10.))
                            .text_color(t.soft)
                            .whitespace_nowrap()
                            .child(label),
                    )
                    .mb(px(0.))
            })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
    }
    fn preview_shelf<T: 'static>(&mut self, event: &DragMoveEvent<T>, cx: &mut Cx) {
        let over = event.bounds.contains(&event.event.position);
        if over && self.shelf_preview.is_none() {
            self.shelf_preview = Some(event.bounds);
            cx.notify();
        }
    }

    // The whole destination accepts drops immediately, even while its face is growing.
    pub fn shelf_drop_box(&self, w: &mut Window, cx: &mut Cx) -> Option<Stateful<Div>> {
        let open = theme::opening("shelf-drop-box", self.shelf_preview.is_some(), w);
        let anchor = self.shelf_preview?;
        let bounds = shelf_bounds(anchor, w.viewport_size().width);
        let t = look();
        let leave = move |app: &mut Browser, position: Point<Pixels>, cx: &mut Cx| {
            if !bounds.contains(&position) && app.shelf_preview.take().is_some() {
                cx.notify();
            }
        };
        let target = div()
            .id("shelf-drop-box")
            .absolute()
            .left(bounds.origin.x)
            .top(bounds.origin.y)
            .w(bounds.size.width)
            .h(bounds.size.height)
            .occlude()
            .role(Role::Group)
            .aria_label(tr("Drop files here to add them."))
            .on_drag_move(
                cx.listener(move |app, e: &DragMoveEvent<drag::Drag>, _, cx| {
                    leave(app, e.event.position, cx)
                }),
            )
            .on_drag_move(
                cx.listener(move |app, e: &DragMoveEvent<ExternalPaths>, _, cx| {
                    leave(app, e.event.position, cx)
                }),
            );
        let face = col()
            .absolute()
            .left((anchor.origin.x - bounds.origin.x) * (1. - open))
            .top_0()
            .w(anchor.size.width + (bounds.size.width - anchor.size.width) * open)
            .h(anchor.size.height + (bounds.size.height - anchor.size.height) * open)
            .overflow_hidden()
            .rounded(theme::round(14.))
            .shadow_lg()
            .border_2()
            .border_color(t.accent)
            .bg(theme::over(
                Rgba {
                    a: 0.10,
                    ..t.accent
                },
                t.panel,
            ))
            .items_center()
            .justify_center()
            .gap(px(7.))
            .text_color(t.ink)
            .text_size(px(13.))
            .font_weight(FontWeight::MEDIUM)
            .whitespace_nowrap()
            .child(symbol("tray.and.arrow.down", 30., t.accent))
            .child(
                div()
                    .opacity(open)
                    .child(tr("Drop files here to add them.")),
            );
        Some(session::shelf_receiver(target.child(face), cx))
    }
    fn tool(&self, i: usize, tool: &Tool, layout: Placement, cx: &mut Cx) -> AnyElement {
        let t = look();
        let labels = self.settings.layout.toolbar.labels;
        let editing = self.customizing();
        let caption = tool.caption_priority().is_some_and(|n| n < layout.captions);
        let search = layout.search;
        let cell = match tool {
            Flexible => row().id(("space", i)).flex_1().h_full(),
            Space => row().id(("space", i)).w(px(16.)).flex_shrink_0().h_full(),
            Navigation => {
                let sides = [
                    ("Back", "chevron.left", false),
                    ("Forward", "chevron.right", true),
                ];
                self.plate()
                    .id("navigation")
                    .children(sides.map(|(cmd, icon, forward)| {
                        let way = self
                            .press(cmd, tr(cmd), icon, self.enabled(cmd), false, false)
                            .when(t.capsules() && matches!(labels, 0 | AUTOMATIC), |d| {
                                d.min_w(px(35.5))
                            });
                        way.tooltip(tip(self.tool_hint(cmd, tr(cmd))))
                            .when(!editing, |d| {
                                d.on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |app, _, w, cx| {
                                        app.held = Some((forward, app.hold(forward, w, cx)))
                                    }),
                                )
                                .on_mouse_up_out(
                                    MouseButton::Left,
                                    cx.listener(move |app, _, _, _| {
                                        app.held.take_if(|h| h.0 == forward);
                                    }),
                                )
                                .on_click(cx.listener(move |app, e: &ClickEvent, w, cx| {
                                    // Held long enough, the list was the answer.
                                    let held = app.held.take().is_none();
                                    if app.enabled(cmd) && (e.is_keyboard() || !held) {
                                        app.run(cmd, w, cx)
                                    }
                                }))
                                .on_mouse_down(
                                    MouseButton::Right,
                                    cx.listener(move |app, _, w, cx| {
                                        cx.stop_propagation();
                                        app.history_menu(forward, w, cx)
                                    }),
                                )
                            })
                            .when(forward && t.tools != theme::ToolStyle::Bare, |d| {
                                d.child(
                                    div()
                                        .absolute()
                                        .left_0()
                                        .top(relative(0.25))
                                        .bottom(relative(0.25))
                                        .w(px(1.))
                                        .bg(t.line)
                                        .when(t.theme.chrome.glass_tools, |d| {
                                            d.top(px(7.)).bottom(px(7.)).bg(t.faint)
                                        }),
                                )
                            })
                            .highlight(
                                rgba(0),
                                if self.enabled(cmd) { t.hover } else { rgba(0) },
                                false,
                            )
                    }))
            }
            Modes => {
                let shown = self.settings.get(self.pane().base()).mode;
                // Keep direct access to each view even with separate capsules.
                let separate = t.capsules() && matches!(labels, 0 | AUTOMATIC);
                let group = if separate {
                    row().flex_shrink_0().gap(px(8.))
                } else {
                    self.plate()
                };
                group.id("modes").children(MODES.iter().enumerate().map(
                    |(n, (cmd, icon, label))| {
                        let button = self
                            .press(*cmd, tr(label), icon, true, !separate && shown == n, false)
                            .when(separate, |d| d.w_full())
                            .aria_selected(shown == n)
                            .tooltip(tip(self.tool_hint(cmd, tr(cmd))))
                            .when(!editing, |d| {
                                d.on_click(cx.listener(move |app, _, w, cx| app.run(cmd, w, cx)))
                            })
                            .highlight(rgba(0), t.hover, false);
                        if separate {
                            self.plate()
                                .w(px(52.))
                                .justify_center()
                                .when(shown == n, |d| d.bg(theme::over(t.pressed, t.tool)))
                                .child(button)
                                .into_any_element()
                        } else {
                            button.into_any_element()
                        }
                    },
                ))
            }
            Command(c) => {
                let Some(&(cmd, icon, lit, _)) = command(c) else {
                    return div().into_any_element();
                };
                let active = self.is_on(cmd);
                let icon = if active && !lit.is_empty() { lit } else { icon };
                let enabled = self.enabled(cmd);
                let action = match (cmd, active) {
                    ("Two Panes", true) => tr("Close Other Pane"),
                    ("Two Panes", false) => tr("Open Second Pane"),
                    ("Get Info", true) => tr("Hide Info"),
                    ("Get Info", false) => tr("Show Info"),
                    _ => tool.title(),
                };
                let mut hint = self.tool_hint(cmd, action.clone());
                if !enabled {
                    let reason = match cmd {
                        _ if self.is_sealed(cmd) => tr("Archives can only be read here"),
                        "New Folder" | "New File" => tr("Return to a folder to create items."),
                        "Cut" | "Copy" | "Rename" | "Move to Trash" | "Quick Look"
                            if self.pane().selected.is_empty() =>
                        {
                            tr("Select an item first.")
                        }
                        _ => tr("Unavailable"),
                    };
                    hint.push_str(&format!("\n{reason}"));
                }
                let pill = active && (lit.is_empty() || labels == 2 || caption);
                self.press(cmd, tool.label(), icon, enabled || editing, pill, caption)
                    .aria_label(action)
                    .when(!lit.is_empty() || cmd == "Get Info", |d| {
                        d.aria_toggled(if active {
                            Toggled::True
                        } else {
                            Toggled::False
                        })
                    })
                    .tooltip(tip(hint))
                    .when(!editing, |d| {
                        d.on_click(cx.listener(move |app, _, w, cx| {
                            if app.enabled(cmd) {
                                app.run(cmd, w, cx)
                            }
                        }))
                    })
            }
            Menu(c) => {
                let Some(&(kind, icon)) = menu(c) else {
                    return div().into_any_element();
                };
                let useful = match kind {
                    "Tags" => self.enabled("Copy"),
                    "Other Pane" => self.panes.len() == 2,
                    _ => true,
                };
                let shelf = kind == "Shelf" && !editing;
                let title = if shelf {
                    locale::trf("Shelf (%d)", &[&self.shelf])
                } else {
                    tool.title()
                };
                self.press(kind, tool.label(), icon, useful || editing, false, caption)
                    .tooltip(tip(if shelf && self.shelf == 0 {
                        format!("{}\n{}", tr("Shelf"), tr("Drop files here to add them."))
                    } else {
                        title.clone()
                    }))
                    .when(shelf, |cell| {
                        let count = self.shelf;
                        session::shelf_target(cell.aria_label(title), cx)
                            .on_drag_move(cx.listener(
                                |app, e: &DragMoveEvent<drag::Drag>, _, cx| {
                                    app.preview_shelf(e, cx)
                                },
                            ))
                            .on_drag_move(cx.listener(
                                |app, e: &DragMoveEvent<ExternalPaths>, _, cx| {
                                    app.preview_shelf(e, cx)
                                },
                            ))
                            .when(count > 0, |cell| {
                                cell.child(
                                    div().absolute().top(px(-2.)).right(px(-1.)).child(
                                        theme::emphasize(
                                            row()
                                                .justify_center()
                                                .min_w(px(15.))
                                                .h(px(15.))
                                                .px(px(3.))
                                                .rounded_full()
                                                .bg(t.accent_fill)
                                                .text_color(t.on_accent)
                                                .text_size(px(10.))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .child(count.to_string()),
                                            ("shelf-badge", count),
                                        ),
                                    ),
                                )
                            })
                    })
                    .when(useful && !editing, |d| {
                        d.on_click(cx.listener(move |app, _, w, cx| {
                            let mut m = Choices::default();
                            app.tool_lines(&mut m, kind);
                            m.open(w, cx)
                        }))
                    })
            }
            Share => {
                let useful = self.enabled("Copy");
                self.press(
                    "Share",
                    tool.label(),
                    &tool.symbol(),
                    useful || editing,
                    false,
                    false,
                )
                .tooltip(tip(tool.title()))
                .when(useful && !editing, |d| {
                    d.on_click(cx.listener(|app, _, _, _| platform::share(app.pane().paths())))
                })
            }
            Folder(path) => {
                let [open, tab, options] = [path.clone(), path.clone(), path.clone()];
                let id = SharedString::from(format!("folder {}", path.display()));
                let cell = self
                    .press(id, tool.label(), &tool.symbol(), true, false, false)
                    .tooltip(tip(paths::short(path)));
                if editing {
                    cell
                } else {
                    let cell = cell
                        .on_click(cx.listener(move |app, e: &ClickEvent, _, cx| {
                            if e.modifiers().platform {
                                app.new_tab(open.clone(), cx)
                            } else {
                                app.go(open.clone(), cx)
                            }
                        }))
                        .on_mouse_down(
                            MouseButton::Middle,
                            cx.listener(move |app, _, _, cx| app.new_tab_behind(tab.clone(), cx)),
                        )
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |app, _, w, cx| {
                                cx.stop_propagation();
                                app.shortcut_menu(options.clone(), w, cx)
                            }),
                        );
                    drag::target(cell, path.clone(), cx)
                }
            }
            Search if search > 0. => div().id("search").child(self.search_field(search, cx)),
            Search => self.plate().id("search").child(
                self.press("Find", tool.label(), "magnifyingglass", true, false, false)
                    .when(t.capsules() && matches!(labels, 0 | AUTOMATIC), |d| {
                        d.min_w(px(34.))
                    })
                    .tooltip(tip(self.tool_hint("Find", self.search_label())))
                    .on_click(cx.listener(|app, _, w, cx| app.run("Find", w, cx))),
            ),
        };
        if !editing {
            let hoverable = match tool {
                Command(c) => self.enabled(c),
                Menu(kind) => match kind.as_str() {
                    "Tags" => self.enabled("Copy"),
                    "Other Pane" => self.enabled("Copy to Other Pane"),
                    _ => true,
                },
                Share => self.enabled("Copy"),
                Folder(_) => true,
                _ => false,
            };
            return if hoverable {
                cell.highlight(rgba(0), t.hover, false).into_any_element()
            } else {
                cell.into_any_element()
            };
        }
        // While the sheet is open everything can be picked up, spaces too. What
        // takes hold lies over the item, whose own buttons would keep the press.
        let accent = t.accent;
        let hold = div()
            .id(("hold", i))
            .absolute()
            .inset_0()
            .occlude()
            .tooltip(tip(tool.title()))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_drag(ToolDrag(tool.clone(), Some(i)), |d, _, _, cx| {
                cx.new(|_| d.clone())
            })
            .drag_over::<ToolDrag>(move |s, _, _, _| s.border_l_2().border_color(accent))
            .on_drop(cx.listener(move |app, d: &ToolDrag, _, cx| {
                cx.stop_propagation();
                app.layout_edit(cx, |l| l.toolbar.drop_at(d.0.clone(), d.1, Some(i)))
            }));
        cell.relative()
            .when(tool.repeats(), |d| {
                d.my(px(8.))
                    .min_w(px(16.))
                    .rounded(theme::round(6.))
                    .border_1()
                    .border_dashed()
                    .border_color(t.faint)
            })
            .child(hold)
            .into_any_element()
    }
    fn tool_lines(&self, m: &mut Choices, kind: &str) {
        match kind {
            "Sort By" => self.sort_lines(m),
            "Tags" => self.tag_lines(m),
            "Shelf" => {
                m.command(self, "Add to Shelf").rule();
                m.commands(self, &["Copy Shelf Here", "Move Shelf Here"])
                    .rule();
                m.command(self, "Clear Shelf");
            }
            _ => {
                m.commands(self, &["Copy to Other Pane", "Move to Other Pane"]);
                m.rule();
                m.commands(self, &["Open in Other Pane", "Same Folder in Other Pane"]);
                m.rule();
                m.commands(self, &["Swap Panes", "Compare Panes"]);
            }
        }
    }
    /// Items the window is too narrow for.
    fn rest_menu(&mut self, from: usize, w: &Window, cx: &mut Cx) {
        let mut m = Choices::default();
        for tool in &self.settings.layout.toolbar.items[from..] {
            match tool {
                Navigation => {
                    m.commands(self, &["Back", "Forward"]);
                }
                Modes => {
                    m.commands(self, &settings::MODES);
                }
                Command(c) => {
                    if let Some(c) = command(c) {
                        m.command(self, c.0);
                    }
                }
                Menu(kind) => {
                    m.sub(tr(kind), |m| self.tool_lines(m, kind));
                }
                Share => {
                    if self.enabled("Copy") {
                        m.share(self.pane().paths());
                    }
                }
                Folder(path) => {
                    let path = path.clone();
                    m.add(tool.title(), |app, _, cx| app.go(path, cx));
                }
                Search => {
                    m.command(self, "Find");
                }
                Space | Flexible => {
                    m.rule();
                }
            }
        }
        m.open(w, cx)
    }
    /// An arrow kept down shows where it leads, as in Finder.
    fn hold(&self, forward: bool, w: &Window, cx: &mut Cx) -> Task<()> {
        cx.spawn_in(w, async move |this, cx| {
            let long = std::time::Duration::from_millis(400);
            cx.background_executor().timer(long).await;
            let _ = this.update_in(cx, |app, w, cx| {
                app.held = None;
                app.history_menu(forward, w, cx)
            });
        })
    }
    /// The folders behind the arrows, the nearest first.
    fn history_menu(&mut self, forward: bool, w: &Window, cx: &mut Cx) {
        let mut m = Choices::default();
        let along = self.pane().history.along(forward).take(15);
        let along: Vec<_> = along.map(|p| p.as_path()).collect();
        let projects = self.pane().history.projects_along(forward);
        let titles = paths::told_apart(&along).into_iter().zip(projects);
        for (n, ((name, inside), projects)) in titles.enumerate() {
            let title = if projects {
                tr("Projects")
            } else {
                paths::titled(name, inside)
            };
            m.add(title, move |app, _, cx| {
                app.step_by(forward, n + 1, cx)
            });
        }
        if !along.is_empty() {
            m.open(w, cx)
        }
    }
    fn shortcut_menu(&mut self, path: PathBuf, w: &Window, cx: &mut Cx) {
        let mut m = Choices::default();
        let [open, tab, old, gone] = [path.clone(), path.clone(), path.clone(), path];
        let again = old.clone();
        let here = self.pane().base().to_owned();
        m.add(tr("Open"), |app, _, cx| app.go(open, cx));
        m.add(tr("Open in New Tab"), |app, _, cx| app.new_tab(tab, cx));
        m.rule();
        m.add(tr("Use Current Folder"), move |app, _, cx| {
            app.swap_shortcut(&old, here, cx)
        });
        m.add(tr("Choose Folder…"), move |app, w, cx| {
            app.choose_folders(false, w, cx, move |app, paths, cx| {
                if let Some(path) = paths.into_iter().next() {
                    app.swap_shortcut(&again, path, cx)
                }
            })
        });
        m.rule();
        m.add(tr("Forget Folder"), move |app, _, cx| {
            app.layout_edit(cx, |l| l.toolbar.drop_at(Folder(gone), None, None))
        });
        m.open(w, cx)
    }
    fn swap_shortcut(&mut self, old: &Path, new: PathBuf, cx: &mut Cx) {
        self.layout_edit(cx, |l| {
            for tool in &mut l.toolbar.items {
                if matches!(tool, Folder(p) if p == old) {
                    *tool = Folder(new.clone())
                }
            }
            l.toolbar.normalize()
        })
    }
    fn toolbar_menu(&mut self, w: &Window, cx: &mut Cx) {
        let mut m = Choices::default();
        self.label_lines(&mut m);
        m.rule();
        let hidden = self.settings.layout.toolbar.hidden;
        let title = tr(if hidden {
            "Show Toolbar"
        } else {
            "Hide Toolbar"
        });
        m.add(title, |app, w, cx| app.run("Hide Toolbar", w, cx));
        m.command(self, "Customize Toolbar…");
        m.open(w, cx)
    }
    fn label_lines(&self, m: &mut Choices) {
        let now = self.settings.layout.toolbar.labels;
        for (labels, title) in PRESENTATIONS {
            m.line(
                tr(title),
                true,
                Some(labels == now),
                None,
                move |app, _, cx| app.layout_edit(cx, |l| l.toolbar.labels = labels),
            );
        }
    }
    pub(super) fn toolbar_action(&mut self, cmd: &str, cx: &mut Cx) -> bool {
        match cmd {
            "Customize Toolbar" => {
                self.panel = "Customize Toolbar";
                if self.settings.layout.toolbar.hidden {
                    self.settings.layout.toolbar.hidden = false;
                    self.save(cx)
                }
            }
            "Reset Toolbar" => self.layout_edit(cx, |l| {
                l.toolbar = Toolbar {
                    hidden: l.toolbar.hidden,
                    ..Toolbar::default()
                }
            }),
            // How it is shown is no edit: undo has nothing to give back.
            "Hide Toolbar" => {
                let bar = &mut self.settings.layout.toolbar;
                bar.hidden = !bar.hidden;
                self.save(cx)
            }
            _ => return false,
        }
        cx.notify();
        true
    }
    /// Everything there is for the toolbar, to be dragged into it.
    pub(super) fn toolbar_sheet(&self, cx: &mut Cx) -> AnyElement {
        let t = look();
        let bar = &self.settings.layout.toolbar;
        let here = Folder(self.pane().base().to_owned());
        let tools = [Navigation, Modes, Search, Share, here]
            .into_iter()
            .chain(COMMANDS.iter().map(|c| Command(c.0.into())))
            .chain(MENUS.iter().map(|m| Menu(m.0.into())))
            .chain([Space, Flexible])
            .filter(|tool| tool.repeats() || !bar.items.contains(tool));
        let cells = tools.enumerate().map(|(i, tool)| {
            let label = match &tool {
                Folder(_) => tr("Folder Shortcut"),
                tool => tool.label(),
            };
            let add = tool.clone();
            let face = if tool.repeats() {
                div()
                    .w(px(if tool == Space { 22. } else { 44. }))
                    .h(px(26.))
                    .rounded(theme::round(5.))
                    .border_1()
                    .border_dashed()
                    .border_color(t.faint)
            } else {
                row()
                    .h(px(30.))
                    .px(px(11.))
                    .rounded_full()
                    .bg(t.button)
                    .child(symbol(&tool.symbol(), 15., t.ink))
            };
            col()
                .id(("offer", i))
                .role(Role::Button)
                .aria_label(tool.title())
                .w(px(76.))
                .py(px(5.))
                .gap(px(4.))
                .items_center()
                .rounded(theme::round(8.))
                .child(face)
                .child(
                    div()
                        .text_size(px(10.))
                        .text_center()
                        .text_color(t.soft)
                        .line_clamp(2)
                        .child(label),
                )
                .on_drag(ToolDrag(tool, None), |d, _, _, cx| cx.new(|_| d.clone()))
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.layout_edit(cx, |l| {
                        l.toolbar.drop_at(add.clone(), None, Some(usize::MAX))
                    })
                }))
                .highlight(rgba(0), t.hover, false)
        });
        let words = |app: &Browser| {
            let now = app.settings.layout.toolbar.labels;
            PRESENTATIONS
                .map(|(labels, title)| {
                    settings::choice(tr(title), labels == now, move |app, _, cx| {
                        app.layout_edit(cx, |l| l.toolbar.labels = labels)
                    })
                })
                .into()
        };
        dialog::sheet(700.)
            .id("tool-sheet")
            // Anything dropped here leaves the toolbar.
            .on_drop(cx.listener(|app, d: &ToolDrag, _, cx| {
                if d.1.is_some() {
                    app.layout_edit(cx, |l| l.toolbar.drop_at(d.0.clone(), d.1, None))
                }
            }))
            .child(dialog::heading(tr("Drag items to or from the toolbar")).flex_shrink_0())
            .child(
                div()
                    .id("tool-offers")
                    .flex_shrink(1.)
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(row().flex_wrap().items_start().children(cells)),
            )
            .child(
                row()
                    .flex_shrink_0()
                    .gap(px(8.))
                    .child(tr("Show"))
                    .child(settings::menu_button("labels", words, self, cx))
                    .child(div().flex_1())
                    .child(view::button(tr("Reset Toolbar"), "Reset Toolbar", cx))
                    .child(view::main_button(tr("Done"), "Dismiss", cx)),
            )
            .into_any_element()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn items_move_join_and_leave() {
        let mut bar = Toolbar::default();
        let first = bar.items[3].clone();
        bar.drop_at(first.clone(), Some(3), Some(1));
        assert_eq!(bar.items[1], first);
        bar.drop_at(first.clone(), Some(1), Some(4));
        assert_eq!(bar.items[3], first);
        // Already there: it moves, it does not double.
        let count = bar.items.len();
        bar.drop_at(first.clone(), None, Some(usize::MAX));
        assert_eq!((bar.items.len(), bar.items.last()), (count, Some(&first)));
        bar.drop_at(Space, None, Some(0));
        bar.drop_at(Space, None, Some(0));
        assert_eq!(bar.items.len(), count + 2);
        bar.drop_at(first.clone(), Some(count + 1), None);
        assert!(!bar.items.contains(&first));
    }
    #[::core::prelude::v1::test]
    fn unknown_items_are_left_out() {
        let text = r#"{"items": ["Search", {"Command": "Copy"}, {"Command": "Gone"},
            {"Command": "Copy"}, "Later", "Space", "Space"], "labels": 9}"#;
        let mut bar: Toolbar = serde_json::from_str(text).unwrap();
        bar.normalize();
        assert_eq!(bar.items, [Search, Command("Copy".into()), Space, Space]);
        assert_eq!(bar.labels, 2);
    }
    #[::core::prelude::v1::test]
    fn a_narrow_toolbar_shrinks_the_search_first() {
        let widths = [80., 120., 8., 40.];
        assert_eq!(fit(&widths, Some(2), 600.), (4, 220.));
        assert_eq!(fit(&widths, Some(2), 460.), (4, 212.));
        assert_eq!(fit(&widths, Some(2), 300.), (4, 0.));
        assert_eq!(fit(&widths, Some(2), 260.), (2, 0.));
        assert_eq!(fit(&widths, None, 250.), (4, 0.));
        assert_eq!(fit(&[], None, 0.), (0, 0.));
    }
    #[::core::prelude::v1::test]
    fn automatic_labels_yield_to_search_and_overflow() {
        let widths = [88., 8., 128., 48., 40., 40., 8., 48.];
        let layout = |room| place(&widths, Some(6), room, [100., 70., 42.]);
        assert_eq!(layout(800.).captions, 3);
        assert_eq!(layout(700.).captions, 1);
        assert_eq!(layout(600.).captions, 0);
        assert!(layout(600.).search >= MIN_SEARCH);
        assert!(!layout(480.).magnifier);
        assert!(layout(350.).magnifier);
        assert!(!place(&widths, None, 350., [0.; 3]).magnifier);
        for room in 110..1000 {
            let plan = layout(room as f32);
            assert!(plan.count > 6 || plan.magnifier);
            let occupied = widths[..plan.count].iter().sum::<f32>()
                + [0., 100., 170., 212.][plan.captions]
                + if plan.count < widths.len() { 60. } else { 0. }
                + if plan.magnifier {
                    48.
                } else {
                    plan.search.max(40.)
                };
            assert!(occupied <= room as f32);
        }
    }
    #[::core::prelude::v1::test]
    fn every_command_is_one_the_menus_have() {
        for (name, ..) in COMMANDS {
            let known = |c: &str| c == *name || c.strip_suffix('…') == Some(name);
            assert!(
                menu::commands().any(known) || *name == "View Options",
                "{name}"
            );
        }
    }
}
