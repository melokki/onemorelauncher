//! Interactive samples, compiled only with dev-tools. No configuration or plugin IO.
use crate::app::{App, Message};
use crate::components::{self, Art, controls::{self, Variant}, dropdown_menu::{self, Action}, list_item, operation::{self, Stage}};
use iced::{Alignment, Element, Length};
use iced::widget::{Column, column, row, text, toggler, pick_list};
use oml_design_system::{Palette, metrics as m};

#[derive(Debug, Clone)]
pub enum Interaction {
    Toggle(bool), Step(i32), Select(String), Accordion, Progress, NextStage,
    Dialog, Confirm, Toast, Error, Menu, Empty, Scrolled(f32), Follow, Dismiss, Expired(u64),
}

pub struct State {
    enabled: bool,
    number: i32,
    choice: String,
    expanded: bool,
    pub animating: bool,
    stage: usize,
    pub dialog: bool,
    empty: bool,
    follow: bool,
    pub notice: Option<Result<String,String>>,
    pub notice_generation: u64,
}
impl Default for State {
    fn default() -> Self {
        Self { enabled: true, number: 8, choice: "Automatic".into(), expanded: false, animating: false, stage: 0, dialog: false, empty: false, follow: true, notice: None, notice_generation: 0 }
    }
}
impl State {
    pub fn leave(&mut self) {
        self.dialog = false;
        self.animating = false;
        self.notice = None;
        self.notice_generation = self.notice_generation.wrapping_add(1);
    }
    pub fn interact(&mut self, action: Interaction) -> Option<Result<String,String>> {
        match action {
            Interaction::Toggle(value) => self.enabled = value,
            Interaction::Step(delta) => self.number = self.number.saturating_add(delta).clamp(1,15),
            Interaction::Select(value) => self.choice = value,
            Interaction::Accordion => self.expanded = !self.expanded,
            Interaction::Progress => self.animating = !self.animating,
            Interaction::NextStage => self.stage = (self.stage + 1) % 5,
            Interaction::Dialog => self.dialog = true,
            Interaction::Confirm if self.dialog => { self.dialog = false; return Some(Ok("Example confirmed.".into())); }
            Interaction::Confirm => {},
            Interaction::Toast => return Some(Ok("Example operation completed.".into())),
            Interaction::Error => return Some(Err("Example error. No real operation was performed.".into())),
            Interaction::Menu => return Some(Ok("Example menu action selected.".into())),
            Interaction::Empty => self.empty = !self.empty,
            Interaction::Scrolled(offset) => self.follow = offset <= 2.0,
            Interaction::Follow => self.follow = true,
            Interaction::Dismiss => self.notice = None,
            Interaction::Expired(generation) if generation == self.notice_generation && matches!(&self.notice, Some(Ok(_))) => self.notice = None,
            Interaction::Expired(_) => {},
        }
        None
    }
}
const LOG: &str = "Resolving example revision\nFetching sample sources\nPreparing example build\nCompiling proc-macro2\nCompiling quote\nCompiling serde\nCompiling example v0.1.0\nwarning: example warning\n  sample diagnostic context\nerror: example error\n  sample error context\nFinished example output";
pub const LOG_ID: &str = "manager-gallery-log";
fn msg(action: Interaction) -> Message { Message::Gallery(action) }
fn button(label: &'static str, action: Interaction, enabled: bool, variant: Variant, p: Palette) -> Element<'static, Message> {
    controls::control(label,msg(action),enabled,variant,controls::COMPACT,p)
}
fn heading(label: &'static str,p: Palette) -> Element<'static,Message> { text(label).size(16).color(p.foreground).into() }

pub fn view(app: &App, p: Palette) -> Column<'_, Message> {
    let state = &app.gallery;
    let stage = [Stage::Preparing,Stage::Source,Stage::Build,Stage::Validate,Stage::Install][state.stage];
    let buttons = row![button("Primary",Interaction::Toast,true,Variant::Primary,p),button("Secondary",Interaction::Toast,true,Variant::Secondary,p),button("Outline",Interaction::Toast,true,Variant::Outline,p),button("Ghost",Interaction::Toast,true,Variant::Ghost,p),button("Destructive",Interaction::Dialog,true,Variant::Destructive,p)].spacing(6);
    let stepper = controls::stepper(i64::from(state.number),(state.number>1).then(|| msg(Interaction::Step(-1))),(state.number<15).then(|| msg(Interaction::Step(1))),p);
    let select = pick_list(vec!["Automatic".to_owned(),"Decimal".to_owned(),"Scientific".to_owned()],Some(state.choice.clone()),|choice| msg(Interaction::Select(choice))).width(156).text_size(m::BODY).padding(6);
    let menu = dropdown_menu::menu("gallery-example".into(),vec![Action::new("Example action","✓",msg(Interaction::Menu)),Action::new("Disabled action","↶",msg(Interaction::Menu)).available(false),Action::new("Example confirmation…","×",msg(Interaction::Dialog)).destructive()],true,p);
    let mut progress = column![row![text(stage.label()).size(m::BODY).width(Length::Fill),button(if state.animating { "Stop animation" } else { "Animate" },Interaction::Progress,true,Variant::Outline,p),button("Next stage",Interaction::NextStage,true,Variant::Ghost,p)].spacing(4).align_y(Alignment::Center)].spacing(8);
    if state.animating { progress = progress.push(operation::indicator(stage,false,p)); }
    let mut content = column![text("Development-only examples. These controls do not modify real settings or packages.").size(m::BODY).color(p.muted),
        heading("Buttons",p),components::group([buttons.into(),row![button("Disabled",Interaction::Toast,false,Variant::Secondary,p), controls::with_tooltip(controls::icon("↻",msg(Interaction::Toast),true,p),"Example icon button",p)].spacing(6).into()],p),
        heading("Preference controls",p), components::group([
            components::preference("Toggle","Example boolean value.",toggler(state.enabled).on_toggle(|value| msg(Interaction::Toggle(value))).into(),p),
            components::preference("Disabled toggle","Read-only example.",toggler(true).into(),p),
            components::preference("Stepper","An integer from 1 to 15.",stepper,p),
            components::preference("Selection","Example enumerated value.",select.into(),p),
        ],p),
        heading("Keyboard hints",p),components::group([oml_design_system::keycap::keys("ctrl+shift+space",false,p),oml_design_system::keycap::keys("alt+enter+esc+up+down",true,p)],p),
        heading("List items and menus",p),list_item::item(row![text("Example extension").size(m::BODY).width(Length::Fill),menu].padding(8).align_y(Alignment::Center).into(),p),
        components::accordion(&app.artwork,"Example accordion",state.expanded,msg(Interaction::Accordion),Some(text("Expanded content").size(m::BODY).color(p.muted).into()),p),
        heading("Progress and output",p),components::group([progress.into(),operation::console_for(LOG,state.follow,LOG_ID,|offset| msg(Interaction::Scrolled(offset)),msg(Interaction::Follow),p)],p),
        heading("Dialogs and notifications",p),row![button("Open dialog",Interaction::Dialog,true,Variant::Outline,p),button("Success toast",Interaction::Toast,true,Variant::Secondary,p),button("Error toast",Interaction::Error,true,Variant::Destructive,p)].spacing(6),
        heading("Empty states",p),button(if state.empty { "Hide example" } else { "Show example" },Interaction::Empty,true,Variant::Outline,p),
    ];
    if state.empty { content = content.push(components::state(&app.artwork,Art::Current,"Example empty state","No real data is being displayed.",p)); }
    content.spacing(12).width(Length::Fill)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gallery_interactions_are_local_and_bounded() {
        let mut state = State::default();
        let _ = state.interact(Interaction::Step(i32::MAX));
        assert_eq!(state.number,15);
        let _ = state.interact(Interaction::Step(i32::MIN));
        assert_eq!(state.number,1);
        for _ in 0..5 { let _ = state.interact(Interaction::NextStage); }
        assert_eq!(state.stage,0);
        let _ = state.interact(Interaction::Dialog);
        assert!(state.dialog);
        assert!(matches!(state.interact(Interaction::Confirm),Some(Ok(_))));
        assert!(!state.dialog);
        state.notice = Some(Ok("Example".into()));
        state.notice_generation = 2;
        let _ = state.interact(Interaction::Expired(1));
        assert!(state.notice.is_some());
        let _ = state.interact(Interaction::Expired(2));
        assert!(state.notice.is_none());
    }
}
