//! Draw one hover surface behind independent navigation and action hit targets.
use crate::app::Message;
use iced::{Element, Length, Rectangle, Renderer, Size, Theme, Vector, Event, mouse};
use iced::advanced::{Clipboard, Layout, Shell, Widget, Renderer as _, layout, overlay, renderer, widget::{Tree, Operation, tree}};
use oml_design_system::Palette;

pub fn item<'a>(content: Element<'a, Message>, p: Palette) -> Element<'a, Message> {
    Element::new(Item { content, p })
}
struct Item<'a> { content: Element<'a, Message>, p: Palette }
#[derive(Default)]
struct Hover(bool);
impl Widget<Message, Theme, Renderer> for Item<'_> {
    fn size(&self) -> Size<Length> { self.content.as_widget().size() }
    fn tag(&self) -> tree::Tag { tree::Tag::of::<Hover>() }
    fn state(&self) -> tree::State { tree::State::new(Hover::default()) }
    fn children(&self) -> Vec<Tree> { vec![Tree::new(&self.content)] }
    fn diff(&self, tree: &mut Tree) { tree.diff_children(&[&self.content]); }
    fn layout(&mut self, tree: &mut Tree, renderer: &Renderer, limits: &layout::Limits) -> layout::Node {
        self.content.as_widget_mut().layout(&mut tree.children[0], renderer, limits)
    }
    fn draw(&self, tree: &Tree, renderer: &mut Renderer, theme: &Theme, style: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle) {
        if cursor.is_over(layout.bounds()) && cursor.is_over(*viewport) {
            renderer.fill_quad(renderer::Quad { bounds: layout.bounds(), border: iced::Border { radius: super::controls::RADIUS.into(), ..Default::default() }, ..Default::default() }, self.p.surface);
        }
        self.content.as_widget().draw(&tree.children[0], renderer, theme, style, layout, cursor, viewport);
    }
    fn update(&mut self, tree: &mut Tree, event: &Event, layout: Layout<'_>, cursor: mouse::Cursor, renderer: &Renderer, clipboard: &mut dyn Clipboard, shell: &mut Shell<'_, Message>, viewport: &Rectangle) {
        let hover = cursor.is_over(layout.bounds()) && cursor.is_over(*viewport);
        let state = tree.state.downcast_mut::<Hover>();
        if state.0 != hover { state.0 = hover; shell.request_redraw(); }
        self.content.as_widget_mut().update(&mut tree.children[0], event, layout, cursor, renderer, clipboard, shell, viewport);
    }
    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        self.content.as_widget_mut().operate(&mut tree.children[0], layout, renderer, operation);
    }
    fn mouse_interaction(&self, tree: &Tree, layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle, renderer: &Renderer) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
    }
    fn overlay<'b>(&'b mut self, tree: &'b mut Tree, layout: Layout<'b>, renderer: &Renderer, viewport: &Rectangle, translation: Vector) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        self.content.as_widget_mut().overlay(&mut tree.children[0], layout, renderer, viewport, translation)
    }
}
