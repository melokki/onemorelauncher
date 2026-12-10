//! Theme-aware Manager components. Artwork is generated locally and cached; no fonts,
//! assets, rendering features or dependencies are added to the workspace.
use crate::app::Message;
use iced::widget::{Column, column, container, image, row, text};
use iced::{Alignment, Color, Element, Length};
use oml_design_system::{Palette, metrics as m};
use std::cell::OnceCell;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Art { Loading, Empty, Current, Offline, Search, Package, Calculator }

#[derive(Default)]
pub struct Artwork { handles: [OnceCell<image::Handle>; 7] }

impl Artwork {
    pub fn get(&self, art: Art, p: Palette) -> image::Handle {
        self.handles[art as usize].get_or_init(|| draw(art, p)).clone()
    }
}

// Draw at twice the intended display size. A small SDF painter supplies antialiased
// edges and uses only semantic theme colors. Handles are cached per active palette.
struct Painter { width: u32, height: u32, pixels: Vec<u8> }
impl Painter {
    fn new(width: u32, height: u32) -> Self {
        Self { width, height, pixels: vec![0; (width * height * 4) as usize] }
    }
    fn shape(&mut self, color: Color, distance: impl Fn(f32, f32) -> f32) {
        for y in 0..self.height { for x in 0..self.width {
            let coverage = (0.5 - distance(x as f32 + 0.5, y as f32 + 0.5)).clamp(0.0, 1.0) * color.a;
            if coverage == 0.0 { continue; }
            let i = ((y * self.width + x) * 4) as usize;
            let old = f32::from(self.pixels[i + 3]) / 255.0;
            let alpha = coverage + old * (1.0 - coverage);
            for (j, channel) in [color.r, color.g, color.b].into_iter().enumerate() {
                self.pixels[i + j] = ((channel * coverage + f32::from(self.pixels[i + j]) / 255.0 * old * (1.0 - coverage)) / alpha * 255.0).round() as u8;
            }
            self.pixels[i + 3] = (alpha * 255.0).round() as u8;
        } }
    }
    fn circle(&mut self, x: f32, y: f32, radius: f32, color: Color) {
        self.shape(color, |px, py| (px - x).hypot(py - y) - radius);
    }
    fn ring(&mut self, x: f32, y: f32, radius: f32, color: Color) {
        self.shape(color, |px, py| ((px - x).hypot(py - y) - radius).abs() - 1.2);
    }
    fn rect(&mut self, center: (f32, f32), half: (f32, f32), radius: f32, color: Color) {
        self.shape(color, |x, y| {
            let dx = (x - center.0).abs() - half.0 + radius;
            let dy = (y - center.1).abs() - half.1 + radius;
            dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - radius
        });
    }
    fn line(&mut self, a: (f32, f32), b: (f32, f32), color: Color) {
        let d = (b.0 - a.0, b.1 - a.1);
        let length = d.0 * d.0 + d.1 * d.1;
        self.shape(color, |x, y| {
            let v = (x - a.0, y - a.1);
            let t = ((v.0 * d.0 + v.1 * d.1) / length).clamp(0.0, 1.0);
            (v.0 - t * d.0).hypot(v.1 - t * d.1) - 2.0
        });
    }
    fn package(&mut self, x: f32, y: f32, p: Palette) {
        self.rect((x, y), (35.0, 35.0), 9.0, p.border);
        self.rect((x, y), (33.0, 33.0), 8.0, p.selection);
        // Isometric extension package.
        let a = (x - 19.0, y - 10.0); let b = (x, y - 21.0);
        let c = (x + 19.0, y - 10.0); let d = (x + 19.0, y + 11.0);
        let e = (x, y + 22.0); let f = (x - 19.0, y + 11.0);
        let mid = (x, y + 1.0);
        for (start, end) in [(a,b),(b,c),(c,d),(d,e),(e,f),(f,a),(a,mid),(mid,c),(mid,e)] { self.line(start,end,p.accent_bright); }
    }
}
fn draw(art: Art, p: Palette) -> image::Handle {
    let small = matches!(art, Art::Package | Art::Calculator);
    let mut b = if small { Painter::new(88, 88) } else { Painter::new(360, 208) };
    if art == Art::Calculator {
        b.rect((44.0,44.0),(35.0,35.0),9.0,p.border);
        b.rect((44.0,44.0),(33.0,33.0),8.0,p.selection);
        b.rect((44.0,44.0),(19.0,24.0),5.0,p.accent_bright);
        b.rect((44.0,44.0),(16.0,21.0),3.0,p.surface);
        b.rect((44.0,32.0),(12.0,5.0),2.0,p.muted);
        for y in [45.0,54.0] { for x in [36.0,44.0,52.0] { b.circle(x,y,2.4,p.accent_bright); } }
    } else if small { b.package(44.0,44.0,p); }
    else {
        b.circle(180.0,104.0,77.0,p.surface);
        b.ring(180.0,104.0,90.0,p.border);
        for (x,y) in [(75.0,55.0),(280.0,50.0),(90.0,155.0)] {
            b.line((x-5.0,y),(x+5.0,y),p.muted);
            b.line((x,y-5.0),(x,y+5.0),p.muted);
        }
        b.package(170.0,94.0,p);
        let (x,y) = (226.0,145.0);
        b.circle(x,y,27.0,p.background); b.ring(x,y,26.0,p.border);
        match art {
            Art::Current => { b.line((x-12.0,y),(x-3.0,y+9.0),p.success); b.line((x-3.0,y+9.0),(x+13.0,y-10.0),p.success); }
            Art::Offline => { b.line((x,y-12.0),(x,y+3.0),p.warning); b.circle(x,y+12.0,2.5,p.warning); }
            Art::Search => { b.ring(x-4.0,y-4.0,10.0,p.accent_bright); b.line((x+4.0,y+4.0),(x+13.0,y+13.0),p.accent_bright); }
            Art::Loading => {
                b.shape(p.accent_bright, |px,py| if px > x+1.0 && py < y-1.0 { 10.0 } else { ((px-x).hypot(py-y)-14.0).abs()-2.0 });
                b.line((x+2.0,y-14.0),(x+12.0,y-14.0),p.accent_bright);
                b.line((x+12.0,y-14.0),(x+12.0,y-23.0),p.accent_bright);
            }
            _ => { b.line((x-12.0,y),(x+12.0,y),p.accent_bright); b.line((x,y-12.0),(x,y+12.0),p.accent_bright); }
        }
    }
    image::Handle::from_rgba(b.width,b.height,b.pixels)
}

pub fn plugin_icon<'a>(artwork: &Artwork, id: &str, size: u32, p: Palette) -> Element<'a, Message> {
    let art = if id == "org.onemorelauncher.calculator" { Art::Calculator } else { Art::Package };
    image(artwork.get(art,p)).width(size).height(size).into()
}

pub fn state<'a>(artwork: &Artwork, art: Art, title: &'static str, detail: &'static str, p: Palette) -> Column<'a, Message> {
    column![container(column![image(artwork.get(art,p)).width(180).height(104), text(title).size(20).color(p.foreground), text(detail).size(m::BODY).color(p.muted)]
        .align_x(iced::alignment::Horizontal::Center).spacing(8)).width(Length::Fill).align_x(iced::alignment::Horizontal::Center).padding([24,12])]
}

pub fn preference<'a>(title: &'a str, detail: &'a str, control: Element<'a, Message>, p: Palette) -> Element<'a, Message> {
    let mut labels = column![text(title).size(15).color(p.foreground)].spacing(4).width(Length::Fill);
    if !detail.is_empty() { labels = labels.push(text(detail).size(m::CAPTION).color(p.muted)); }
    row![labels, control].spacing(16).align_y(Alignment::Center).into()
}

pub fn permissions(capabilities: &[oml_plugin_sdk::manifest::Capability]) -> String {
    use oml_plugin_sdk::manifest::Capability;
    if capabilities.is_empty() { return "No host permissions requested".into(); }
    capabilities.iter().map(|capability| match capability {
        Capability::ClipboardWrite => "Write to clipboard", Capability::OpenUrl => "Open links",
        Capability::Background => "Run in background", Capability::InvocationContext => "Receive invocation context",
    }).collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn artwork_renders_and_reuses_handles_for_each_theme() {
        for theme in [oml_design_system::LauncherTheme::dark().unwrap(), oml_design_system::LauncherTheme::light().unwrap()] {
            let artwork = Artwork::default();
            for art in [Art::Loading,Art::Empty,Art::Current,Art::Offline,Art::Search,Art::Package,Art::Calculator] {
                let a = artwork.get(art,theme.palette);
                assert_eq!(a, artwork.get(art,theme.palette));
            }
        }
    }
}
