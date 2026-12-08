use makepad_widgets::*;

use super::App;

script_mod! {
    use mod.prelude.widgets.*
    use mod.widgets.*

    let OverlayFrame = View{
        visible: false
        new_batch: true
        width: Fill
        height: Fill
        align: Align{x: 0.5 y: 0.14}
        padding: Inset{top: 24 left: 16 right: 16 bottom: 16}
    }

    let OverlayCard = RoundedView{
        width: 620
        height: Fit
        flow: Down
        padding: Inset{left: 14 right: 14 top: 10 bottom: 10}
        spacing: 8
        draw_bg.color: theme.color_surface_container_high
        draw_bg.border_radius: 8.0

        overlay_title := Label{
            width: Fill
            draw_text.color: theme.color_primary
        }
    }

    let InputOverlayCard = OverlayCard{
        overlay_input := TextInput{}
    }

    let ListOverlayCard = OverlayCard{
        overlay_list := OverlayList{}
    }

    startup() do #(App::script_component(vm)){
        ui: Root{
            main_window := Window{
                window.inner_size: vec2(1280, 760)
                window.title: "Koma [Sheet 1] — CONTENT INPUT"
                caption_bar +: {
                    draw_bg +: {
                        color: theme.color_surface
                        overview_color: uniform(mix(theme.color_surface, #0, 0.3))
                        overview_t: uniform(0.0)
                        pixel: fn() {
                            let c = self.color.mix(self.overview_color, self.overview_t)
                            if self.color_unfocused.x < 0.0 { return Pal.premul(c) }
                            return Pal.premul(self.color_unfocused.mix(c, self.window_focus))
                        }
                    }
                    caption_label +: {
                        flow: Overlay
                        overview_actions := View{
                            width: Fill
                            height: Fill
                            align: Align{x: 1.0 y: 0.5}
                            padding: Inset{right: 6}

                            overview_button := ButtonFlatter{
                                text: ""
                                grab_key_focus: false
                                width: 24
                                height: 22
                                padding: Inset{left: 4 right: 4 top: 2 bottom: 2}
                                icon_walk: Walk{width: 14 height: 14}
                                draw_icon +: {
                                    svg: crate_resource("makepad_widgets:resources/icons/icon_layout.svg")
                                }
                            }
                        }
                    }
                }
                body +: {
                    flow: Overlay
                    padding: 0
                    spacing: 0

                    sheet_strip := SheetStrip{
                        width: Fill
                        height: Fill
                    }

                    sheet_line_menu_overlay := View{
                        width: Fit
                        height: Fill
                        align: Align{x: 0.0 y: 0.5}
                        padding: Inset{left: 6}

                        sheet_line_menu := LineMenu{
                            scroll_view: ""
                            follow_scroll: false
                        }
                    }

                    palette_overlay := OverlayFrame{
                        prompt_bar := InputOverlayCard{
                            overlay_title +: {
                                text: "Palette:"
                            }

                            palette_candidates := OverlayList{
                                visible: false
                            }
                        }
                    }

                    drawer_overlay := OverlayFrame{
                        drawer_card := ListOverlayCard{
                            overlay_title +: {
                                text: "Drawer (Enter: place, d/x: discard, u: restore, Tab/Esc: close)"
                            }

                            overlay_list +: {
                                empty_text: "(drawer is empty — press 'a' in Koma Mode to stow focused koma)"
                            }
                        }
                    }

                    notifications_overlay := OverlayFrame{
                        notifications_card := ListOverlayCard{
                            overlay_title +: {
                                text: "Notifications (Enter: jump to koma, r: toggle read, m/Esc: close)"
                            }

                            overlay_list +: {
                                empty_text: "(no notifications)"
                            }
                        }
                    }

                    status_overlay := OverlayFrame{
                        status_card := ListOverlayCard{
                            overlay_title +: {
                                text: "Status (Enter: jump to koma, g/Esc: close)"
                            }

                            overlay_list +: {
                                height: 320
                                empty_text: "(no active program status)"
                            }
                        }
                    }

                    shortcuts_overlay := OverlayFrame{
                        shortcuts_card := InputOverlayCard{
                            overlay_title +: {
                                text: "Shortcuts (↑/↓: scroll, Esc: close)"
                            }

                            overlay_input +: {
                                empty_text: "Search shortcuts"
                            }

                            shortcuts_scroll := ScrollYView{
                                width: Fill
                                height: 420
                                flow: Down

                                shortcuts_help := ShortcutHelp{
                                    width: Fill
                                    height: Fit
                                    search_height: 0.0
                                    pad: 4.0
                                    draw_bg.border_size: 0.0
                                    draw_bg.color: #0000
                                }
                            }
                        }
                    }

                    close_sheet_dialog := DangerDialog{
                        size: Sm
                        content +: {
                            body +: {
                                close_sheet_dialog_body := Label{
                                    width: Fill
                                    text: ""
                                }
                            }
                        }
                    }

                    web_modal_dialog := Dialog{
                        size: Sm
                        content +: {
                            body +: {
                                spacing: 8
                                web_modal_origin := Label{
                                    width: Fill
                                    text: ""
                                    draw_text.color: #x8b95b5
                                }
                                web_modal_message := Label{
                                    width: Fill
                                    text: ""
                                }
                                web_modal_input := TextInput{
                                    visible: false
                                    width: Fill
                                    empty_text: ""
                                }
                                web_modal_password := TextInput{
                                    visible: false
                                    width: Fill
                                    is_password: true
                                    empty_text: "Password"
                                }
                            }
                        }
                    }

                    toaster := Toaster{place: BottomEnd}
                }
            }
        }
    }
}
