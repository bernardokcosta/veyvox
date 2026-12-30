//! Small things that many screens show.

mod avatar;
mod badge;
mod banner;
mod bubble;
mod controls;
mod crop;
mod form;
mod gradient;
mod header;
mod icon;
mod notice;
mod number_field;
mod permission_list;
mod picture;
mod readable;
pub(crate) mod shapes;
mod source_link;
mod stack;
mod text_field;
mod title;
mod toast;
mod tooltip;

pub(crate) use avatar::{Avatar, Family, status_class, status_text};
pub(crate) use badge::{BotBadge, CountBadge, shortened};
pub(crate) use banner::Banner;
pub(crate) use bubble::{Bubble, BubbleLayer, Bubbles, Side};
pub(crate) use controls::{
    BARE_THUMB, Check, OWN_LINE, Say, Select, Slider, Spinner, ThreeWay, Toggle,
};
pub(crate) use crop::Crop;
pub(crate) use form::{Group, Radio, SaveBar, SwitchRow};
pub(crate) use gradient::{PEOPLE, person_gradient, space_gradient};
pub(crate) use header::HeaderButton;
pub(crate) use icon::{Crossed, Drawn, Icon, Silent};
pub(crate) use notice::{Problem, Waiting};
pub(crate) use number_field::NumberField;
pub(crate) use permission_list::PermissionList;
pub(crate) use picture::{initial, picture_address};
pub(crate) use readable::{readable, tint};
pub(crate) use source_link::SourceLink;
pub(crate) use stack::{AvatarStack, Face};
pub(crate) use text_field::TextField;
pub(crate) use title::{TitleLayer, Titles};
pub(crate) use toast::{ToastLayer, Toasts, Tone, use_toasts};
pub(crate) use tooltip::{Tip, Tooltip, TooltipLayer};
