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

pub struct Action { pub label: &'static str, pub icon: &'static str, pub message: Message, pub destructive: bool }
impl Action {
    pub fn new(label: &'static str, icon: &'static str, message: Message) -> Self { Self { label, icon, message, destructive: false } }
    pub fn destructive(mut self) -> Self { self.destructive = true; self }
}

pub fn menu(key: String, actions: Vec<Action>, enabled: bool, p: Palette) -> Element<'static, Message> {
    Element::new(Menu { key, actions, enabled, p })
}
struct Menu { key: String, actions: Vec<Action>, enabled: bool, p: Palette }
#[derive(Default)]
struct State { key: String, labels: Vec<&'static str>, open: bool, focused: bool, selected: usize, pressed: Option<usize> }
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
    fn state(&self) -> tree::State { tree::State::new(State { key: self.key.clone(), labels: self.actions.iter().map(|a| a.label).collect(), ..State::default() }) }
    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        let labels: Vec<_> = self.actions.iter().map(|a| a.label).collect();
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
            state.selected = 0;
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
        let mut items = column![].spacing(0);
        for action in &self.actions {
            let color = if action.destructive { self.p.danger } else { self.p.foreground };
            items = items.push(row![text(action.icon).size(15).width(20).color(if action.destructive { self.p.danger } else { self.p.muted }), text(action.label).size(controls::FONT).color(color)].spacing(6).height(ROW).align_y(iced::Alignment::Center).padding([0,8]));
        }
        let content: Element<'_, Message> = container(items).width(Length::Fill).height(Length::Fill).padding(INSET).into();
        let content_tree = Tree::new(&content);
        Some(overlay::Element::new(Box::new(Popup { state, actions: &self.actions, anchor, p: self.p, content, content_tree })))
    }
}

struct Popup<'a> { state: &'a mut State, actions: &'a [Action], anchor: Rectangle, p: Palette, content: Element<'a, Message>, content_tree: Tree }
impl Overlay<Message, Theme, Renderer> for Popup<'_> {
    fn layout(&mut self, renderer: &Renderer, bounds: Size) -> layout::Node {
        let size = Size::new(WIDTH.min(bounds.width), (ROW * self.actions.len() as f32 + 2.0*INSET).min(bounds.height));
        let node = self.content.as_widget_mut().layout(&mut self.content_tree, renderer, &layout::Limits::new(size,size));
        node.move_to(popup_origin(self.anchor, size, bounds))
    }
    fn draw(&self, renderer: &mut Renderer, theme: &Theme, style: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor) {
        let b = layout.bounds();
        quad(renderer,b,self.p.surface,controls::RADIUS,self.p.border);
        let selected = Rectangle { x: b.x+INSET, y: b.y+INSET+ROW*self.state.selected as f32, width: (b.width-2.0*INSET).max(0.0), height: ROW };
        if selected.y + selected.height <= b.y+b.height { quad(renderer,selected,self.p.selection,4.0,Color::TRANSPARENT); }
        for (i, action) in self.actions.iter().enumerate() {
            if i > 0 && action.destructive && !self.actions[i-1].destructive {
                quad(renderer,Rectangle { x:b.x+INSET,y:b.y+INSET+ROW*i as f32,width:(b.width-2.0*INSET).max(0.0),height:1.0 },self.p.border,0.0,Color::TRANSPARENT);
            }
        }
        self.content.as_widget().draw(&self.content_tree,renderer,theme,style,layout,cursor,&b);
    }
    fn update(&mut self,event: &Event,layout: Layout<'_>,cursor: mouse::Cursor,_: &Renderer,_: &mut dyn Clipboard,shell: &mut Shell<'_,Message>) {
        let hit = cursor.position().and_then(|point| hit_index(layout.bounds(),point,self.actions.len()));
        match event {
            Event::Mouse(mouse::Event::CursorMoved { .. }) => { if let Some(i) = hit { self.state.selected = i; shell.request_redraw(); } }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if let Some(i) = hit { self.state.selected = i; self.state.pressed = Some(i); } else { self.state.close(); shell.invalidate_layout(); }
                shell.capture_event(); shell.request_redraw();
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                if let Some(i) = hit.filter(|i| Some(*i) == self.state.pressed) { shell.publish(self.actions[i].message.clone()); self.state.close(); shell.invalidate_layout(); }
                self.state.pressed = None;
                shell.capture_event(); shell.request_redraw();
            }
            Event::Keyboard(keyboard::Event::KeyPressed { key, repeat, .. }) => {
                use keyboard::{Key, key::Named};
                match key {
                    Key::Named(Named::Escape | Named::Tab) => self.state.close(),
                    Key::Named(Named::ArrowDown) => self.state.selected = (self.state.selected+1)%self.actions.len(),
                    Key::Named(Named::ArrowUp) => self.state.selected = (self.state.selected+self.actions.len()-1)%self.actions.len(),
                    Key::Named(Named::Enter | Named::Space) if !*repeat => { shell.publish(self.actions[self.state.selected].message.clone()); self.state.close(); }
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
        if cursor.is_over(layout.bounds()) { mouse::Interaction::Pointer } else { mouse::Interaction::None }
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
