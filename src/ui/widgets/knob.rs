//! Knob widget — wraps ParamSlider with a label above.

use nih_plug::prelude::Param;
use nih_plug_vizia::vizia::prelude::*;
use nih_plug_vizia::widgets::ParamSlider;

use super::super::theme::*;

pub struct KnobWidget;

impl KnobWidget {
    pub fn new<'a, L, Params, P, FMap>(
        cx:           &'a mut Context,
        params:       L,
        param_getter: FMap,
        label:        &'a str,
    ) -> Handle<'a, VStack>
    where
        L:      Lens<Target = Params> + Clone,
        Params: 'static,
        P:      Param + 'static,
        FMap:   Fn(&Params) -> &P + Copy + Send + Sync + 'static,
    {
        VStack::new(cx, move |cx| {
            Label::new(cx, label)
                .color(vizia_color(COLOR_TEXT_DIM))
                .font_size(FONT_SIZE_LABEL)
                .font_family(vec![FamilyOwned::Name(FONT_FAMILY_SANS.to_string())])
                .width(Percentage(100.0))
                .height(Pixels(15.0))
                .child_top(Stretch(1.0))
                .child_bottom(Stretch(1.0))
                .child_left(Stretch(1.0))
                .child_right(Stretch(1.0));

            ParamSlider::new(cx, params, param_getter)
                .width(Percentage(100.0))
                .height(Stretch(1.0));
        })
        .background_color(vizia_color(COLOR_BG_MID))
    }
}
