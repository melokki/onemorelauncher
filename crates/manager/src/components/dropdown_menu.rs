//! An independently sized action overlay, not a selection input.
use crate::app::Message;
use iced::{Border, Color, Element, Event, Length, Point, Rectangle, Renderer, Size, Theme, Vector, keyboard, mouse, window};
use iced::advanced::{Clipboard, Layout, Overlay, Renderer as _, Shell, Widget, layout, overlay, renderer, widget::{Tree, tree, Operation, operation::Focusable}};
use iced::widget::{column, container, row, text};
use oml_design_system::Palette;
use super::controls;

const WIDTH: f32 = 212.0;
const ROW: f32 = 30.0;
const INSET: f32 = 4.0;
const GAP: f32 = 4.0;

pub struct Action { pub label: &'static str, pub icon: &'static str, pub message: Message, pub destructive: bool, pub available: bool }
impl Action {
    pub fn new(label: &'static str, icon: &'static str, message: Message) -> Self { Self { label, icon, message, destructive: false, available: true } }
    pub fn available(mut self, available: bool) -> Self { self.available = available; self }
    pub fn destructive(mut self) -> Self { self.destructive = true; self }
}

pub fn menu(key: String, actions: Vec<Action>, enabled: bool, p: Palette) -> Element<'static, Message> {
    let enabled = enabled && actions.iter().any(|action| action.available);
    let content = menu_content(&actions, p);
    Element::new(Menu { key, actions, enabled, p, content })
}
struct Menu { key: String, actions: Vec<Action>, enabled: bool, p: Palette, content: Element<'static, Message> }

fn menu_content(actions: &[Action], p: Palette) -> Element<'static, Message> {
    let mut items = column![].spacing(0);
    for action in actions {
        let color = if !action.available { Color::from_rgba(p.muted.r, p.muted.g, p.muted.b, 0.55) } else if action.destructive { p.danger } else { p.foreground };
        let icon_color = if !action.available || action.destructive { color } else { p.muted };
        items = items.push(row![text(action.icon).size(15).width(20).color(icon_color), text(action.label).size(controls::FONT).color(color)].spacing(6).height(ROW).align_y(iced::Alignment::Center).padding([0,8]));
    }
    container(items).width(Length::Fill).height(Length::Fill).padding(INSET).into()
}

fn signature(actions: &[Action]) -> Vec<(&'static str, bool)> {
    actions.iter().map(|action| (action.label, action.available)).collect()
}

fn next_available(actions: &[Action], current: usize, forward: bool) -> Option<usize> {
    (1..=actions.len()).map(|offset| {
        if forward { (current + offset) % actions.len() } else { (current + actions.len() - offset) % actions.len() }
    }).find(|&index| actions[index].available)
}
#[derive(Default)]
struct State { key: String, labels: Vec<(&'static str, bool)>, open: bool, focused: bool, selected: usize, pressed: Option<usize> }
impl State {
    fn close(&mut self) { self.open = false; self.pressed = None; }
}
impl Focusable for State {
    fn is_focused(&self) -> bool { self.focused }
    fn focus(&mut self) { self.focused = true; }
    fn unfocus(&mut self) { self.focused = false; self.close(); }
}
impl Widget<Message, Theme, Renderer> for Menu {
    fn size(&self) -> Size<Length> { Size::new(Length::Fixed(controls::COMPACT), Length::Fixed(controls::COMPACT)) }
    fn tag(&self) -> tree::Tag { tree::Tag::of::<State>() }
    fn state(&self) -> tree::State { tree::State::new(State { key: self.key.clone(), labels: signature(&self.actions), ..State::default() }) }
    // Iced can construct the overlay again between layout and drawing. Keep the
    // paragraph/widget state in the parent tree, not in the temporary Popup.
    fn children(&self) -> Vec<Tree> { vec![Tree::new(&self.content)] }
    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&[&self.content]);
        let state = tree.state.downcast_mut::<State>();
        let labels = signature(&self.actions);
        if state.key != self.key || state.labels != labels || !self.enabled || labels.is_empty() {
            *state = State { key: self.key.clone(), labels, ..State::default() };
        }
    }
    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::Node::new(limits.resolve(Length::Fixed(controls::COMPACT), Length::Fixed(controls::COMPACT), Size::new(controls::COMPACT, controls::COMPACT)))
    }
    fn draw(&self, tree: &Tree, renderer: &mut Renderer, _: &Theme, _: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor, _: &Rectangle) {
        let bounds = layout.bounds();
        let state = tree.state.downcast_ref::<State>();
        if self.enabled && (state.open || state.focused || cursor.is_over(bounds)) {
            quad(renderer, bounds, self.p.surface, controls::RADIUS, if state.focused { self.p.accent } else { self.p.border });
        }
        for offset in [-5.0, 0.0, 5.0] {
            quad(renderer, Rectangle { x: bounds.x + bounds.width/2.0 + offset - 1.4, y: bounds.y + bounds.height/2.0 - 1.4, width: 2.8, height: 2.8 }, if self.enabled { self.p.foreground } else { self.p.muted }, 1.4, Color::TRANSPARENT);
        }
    }
    fn update(&mut self, tree: &mut Tree, event: &Event, layout: Layout<'_>, cursor: mouse::Cursor, _: &Renderer, _: &mut dyn Clipboard, shell: &mut Shell<'_, Message>, viewport: &Rectangle) {
        if !self.enabled || self.actions.is_empty() { return; }
        let state = tree.state.downcast_mut::<State>();
        let clicked = matches!(event, Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))) && cursor.is_over(layout.bounds()) && cursor.is_over(*viewport);
        let key = state.focused && matches!(event, Event::Keyboard(keyboard::Event::KeyPressed { key: keyboard::Key::Named(keyboard::key::Named::Enter | keyboard::key::Named::Space | keyboard::key::Named::ArrowDown), repeat: false, .. }));
        if clicked || key {
            state.open = !state.open;
            state.selected = self.actions.iter().position(|action| action.available).unwrap_or(0);
            state.pressed = None;
            shell.capture_event(); shell.invalidate_layout(); shell.request_redraw();
        }
        if matches!(event, Event::Mouse(mouse::Event::CursorMoved { .. } | mouse::Event::CursorLeft)) { shell.request_redraw(); }
    }
    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, _: &Renderer, operation: &mut dyn Operation) {
        if self.enabled && !self.actions.is_empty() { operation.focusable(None, layout.bounds(), tree.state.downcast_mut::<State>()); }
    }
    fn mouse_interaction(&self, _: &Tree, layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle, _: &Renderer) -> mouse::Interaction {
        if self.enabled && !self.actions.is_empty() && cursor.is_over(layout.bounds()) && cursor.is_over(*viewport) { mouse::Interaction::Pointer } else { mouse::Interaction::None }
    }
    fn overlay<'a>(&'a mut self, tree: &'a mut Tree, layout: Layout<'a>, _: &Renderer, viewport: &Rectangle, translation: Vector) -> Option<overlay::Element<'a, Message, Theme, Renderer>> {
        let state = tree.state.downcast_mut::<State>();
        if !state.open || !self.enabled || self.actions.is_empty() { return None; }
        let mut anchor = layout.bounds();
        if !anchor.intersects(viewport) { state.close(); return None; }
        anchor.x += translation.x; anchor.y += translation.y;
        Some(overlay::Element::new(Box::new(Popup { state, actions: &self.actions, anchor, p: self.p, content: &mut self.content, content_tree: &mut tree.children[0] })))
    }
}

struct Popup<'a> { state: &'a mut State, actions: &'a [Action], anchor: Rectangle, p: Palette, content: &'a mut Element<'static, Message>, content_tree: &'a mut Tree }
impl Overlay<Message, Theme, Renderer> for Popup<'_> {
    fn layout(&mut self, renderer: &Renderer, bounds: Size) -> layout::Node {
        let size = Size::new(WIDTH.min(bounds.width), (ROW * self.actions.len() as f32 + 2.0*INSET).min(bounds.height));
        let node = self.content.as_widget_mut().layout(self.content_tree, renderer, &layout::Limits::new(size,size));
        node.move_to(popup_origin(self.anchor, size, bounds))
    }
    fn draw(&self, renderer: &mut Renderer, theme: &Theme, style: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor) {
        let b = layout.bounds();
        quad(renderer,b,self.p.surface,controls::RADIUS,self.p.border);
        let selected = Rectangle { x: b.x+INSET, y: b.y+INSET+ROW*self.state.selected as f32, width: (b.width-2.0*INSET).max(0.0), height: ROW };
        if self.actions[self.state.selected].available && selected.y + selected.height <= b.y+b.height { quad(renderer,selected,self.p.selection,4.0,Color::TRANSPARENT); }
        for (i, action) in self.actions.iter().enumerate() {
            if i > 0 && action.destructive && !self.actions[i-1].destructive {
                quad(renderer,Rectangle { x:b.x+INSET,y:b.y+INSET+ROW*i as f32,width:(b.width-2.0*INSET).max(0.0),height:1.0 },self.p.border,0.0,Color::TRANSPARENT);
            }
        }
        self.content.as_widget().draw(self.content_tree,renderer,theme,style,layout,cursor,&b);
    }
    fn update(&mut self,event: &Event,layout: Layout<'_>,cursor: mouse::Cursor,_: &Renderer,_: &mut dyn Clipboard,shell: &mut Shell<'_,Message>) {
        let hit = cursor.position().and_then(|point| hit_index(layout.bounds(),point,self.actions.len()));
        match event {
            Event::Mouse(mouse::Event::CursorMoved { .. }) => { if let Some(i) = hit.filter(|&i| self.actions[i].available) { self.state.selected = i; shell.request_redraw(); } }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                self.state.pressed = None;
                if let Some(i) = hit.filter(|&i| self.actions[i].available) { self.state.selected = i; self.state.pressed = Some(i); }
                else if !cursor.is_over(layout.bounds()) { self.state.close(); shell.invalidate_layout(); }
                shell.capture_event(); shell.request_redraw();
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                if let Some(i) = hit.filter(|i| Some(*i) == self.state.pressed && self.actions[*i].available) { shell.publish(self.actions[i].message.clone()); self.state.close(); shell.invalidate_layout(); }
                self.state.pressed = None;
                shell.capture_event(); shell.request_redraw();
            }
            Event::Keyboard(keyboard::Event::KeyPressed { key, repeat, .. }) => {
                use keyboard::{Key, key::Named};
                match key {
                    Key::Named(Named::Escape | Named::Tab) => self.state.close(),
                    Key::Named(Named::ArrowDown) => { if let Some(i) = next_available(self.actions, self.state.selected, true) { self.state.selected = i; } },
                    Key::Named(Named::ArrowUp) => { if let Some(i) = next_available(self.actions, self.state.selected, false) { self.state.selected = i; } },
                    Key::Named(Named::Enter | Named::Space) if !*repeat && self.actions[self.state.selected].available => { shell.publish(self.actions[self.state.selected].message.clone()); self.state.close(); }
                    _ => return,
                }
                if !self.state.open { shell.invalidate_layout(); }
                shell.capture_event(); shell.request_redraw();
            }
            Event::Mouse(mouse::Event::WheelScrolled { .. }) | Event::Window(window::Event::Unfocused) => { self.state.close(); shell.invalidate_layout(); shell.request_redraw(); }
            _ => {}
        }
    }
    fn mouse_interaction(&self, layout: Layout<'_>,cursor: mouse::Cursor,_: &Renderer) -> mouse::Interaction {
        if cursor.position().and_then(|point| hit_index(layout.bounds(),point,self.actions.len())).is_some_and(|i| self.actions[i].available) { mouse::Interaction::Pointer } else { mouse::Interaction::None }
    }
}
fn quad(renderer: &mut Renderer,bounds: Rectangle,color: Color,radius: f32,border: Color) {
    renderer.fill_quad(renderer::Quad { bounds,border:Border { color:border,width:if border == Color::TRANSPARENT {0.0} else {1.0},radius:radius.into() },..Default::default() },color);
}
fn popup_origin(anchor: Rectangle,size: Size,window: Size) -> Point {
    let x = (anchor.x+anchor.width-size.width).clamp(0.0,(window.width-size.width).max(0.0));
    let below = anchor.y+anchor.height+GAP;
    let y = if below+size.height <= window.height { below } else { anchor.y-GAP-size.height };
    Point::new(x,y.clamp(0.0,(window.height-size.height).max(0.0)))
}
fn hit_index(bounds: Rectangle,point: Point,count: usize) -> Option<usize> {
    if point.x < bounds.x+INSET || point.x >= bounds.x+bounds.width-INSET || point.y < bounds.y+INSET || point.y >= bounds.y+bounds.height-INSET { return None; }
    let i = ((point.y-bounds.y-INSET)/ROW) as usize;
    (i < count).then_some(i)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn menu_content_has_persistent_child_state_and_availability_changes_close_it() {
        let p = oml_design_system::LauncherTheme::dark().unwrap().palette;
        let make = |available| menu("test".into(), vec![
            Action::new("Restore", "", Message::CancelDialog).available(available),
            Action::new("Uninstall", "", Message::CancelDialog)], true, p);
        let initial = make(true);
        let mut tree = Tree::new(&initial);
        assert_eq!(tree.children.len(), 1);
        tree.state.downcast_mut::<State>().open = true;
        let unchanged = make(true);
        unchanged.as_widget().diff(&mut tree);
        assert!(tree.state.downcast_ref::<State>().open);
        assert_eq!(tree.children.len(), 1);
        make(false).as_widget().diff(&mut tree);
        assert!(!tree.state.downcast_ref::<State>().open);
    }
    #[test]
    fn keyboard_skips_disabled_items_in_both_directions() {
        let actions = vec![Action::new("Restore", "", Message::CancelDialog).available(false),
            Action::new("Rollback", "", Message::CancelDialog),
            Action::new("Uninstall", "", Message::CancelDialog)];
        assert_eq!(next_available(&actions, 2, true), Some(1));
        assert_eq!(next_available(&actions, 1, false), Some(2));
        assert_eq!(next_available(&actions[..1], 0, true), None);
        assert_eq!(next_available(&[], 0, false), None);
    }
    #[test]
    fn anchor_flips_and_clamps_to_window() {
        let size = Size::new(212.0,98.0); let window = Size::new(300.0,300.0);
        let anchor = Rectangle { x:260.0,y:20.0,width:28.0,height:28.0 };
        assert_eq!(popup_origin(anchor,size,window),Point::new(76.0,52.0));
        assert_eq!(popup_origin(Rectangle {y:250.0,..anchor},size,window).y,148.0);
        assert_eq!(popup_origin(Rectangle {x:0.0,..anchor},size,window).x,0.0);
    }
    #[test]
    fn padding_is_not_an_action_and_rows_have_distinct_targets() {
        let b = Rectangle {x:10.0,y:20.0,width:212.0,height:98.0};
        assert_eq!(hit_index(b,Point::new(20.0,21.0),3),None);
        assert_eq!(hit_index(b,Point::new(20.0,24.0),3),Some(0));
        assert_eq!(hit_index(b,Point::new(20.0,54.0),3),Some(1));
        assert_eq!(hit_index(b,Point::new(20.0,114.0),3),None);
    }
}
