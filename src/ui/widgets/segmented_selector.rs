//! Segmented selector widget — displays an enum parameter as a row of
//! labelled segments. Currently uses ParamSlider as the interaction backend.

use nih_plug::prelude::Param;
use nih_plug_vizia::vizia::prelude::*;
use nih_plug_vizia::widgets::ParamSlider;

pub struct SegmentedSelector;

impl SegmentedSelector {
    pub fn new<'a, L, Params, P, FMap>(
        cx:           &'a mut Context,
        params:       L,
        param_getter: FMap,
    ) -> Handle<'a, HStack>
    where
        L:      Lens<Target = Params> + Clone,
        Params: 'static,
        P:      Param + 'static,
        FMap:   Fn(&Params) -> &P + Copy + Send + Sync + 'static,
    {
        HStack::new(cx, move |cx| {
            ParamSlider::new(cx, params, param_getter)
                .width(Percentage(100.0))
                .height(Percentage(100.0));
        })
    }
}
