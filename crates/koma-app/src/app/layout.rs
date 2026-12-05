use makepad_widgets::*;

use super::App;

script_mod! {
    use mod.prelude.widgets.*
    use mod.widgets.*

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

                    palette_overlay := View{
                        visible: false
                        new_batch: true
                        width: Fill
                        height: Fill
                        align: Align{x: 0.5 y: 0.12}
                        padding: Inset{top: 24 left: 16 right: 16 bottom: 16}

                        prompt_bar := RoundedView{
                            width: 580
                            height: Fit
                            flow: Down
                            padding: Inset{left: 14 right: 14 top: 10 bottom: 10}
                            spacing: 8
                            draw_bg.color: theme.color_surface_container_high
                            draw_bg.border_radius: 8.0

                            View{
                                width: Fill
                                height: Fit
                                flow: Right
                                align: Align{x: 0.0 y: 0.5}
                                spacing: 8

                                prompt_label := Label{
                                    width: Fit
                                    text: "Palette:"
                                    draw_text.color: theme.color_primary
                                }

                                prompt_input := TextInputFlat{
                                    width: Fill
                                    height: Fit
                                }

                                btn_prompt_cancel := ButtonFlat{
                                    text: "Esc"
                                }
                            }

                            palette_candidates := OverlayList{
                                visible: false
                                width: Fill
                                height: 260
                            }
                        }
                    }

                    drawer_overlay := View{
                        visible: false
                        new_batch: true
                        width: Fill
                        height: Fill
                        align: Align{x: 0.5 y: 0.14}
                        padding: Inset{top: 24 left: 16 right: 16 bottom: 16}

                        drawer_card := RoundedView{
                            width: 620
                            height: Fit
                            flow: Down
                            padding: Inset{left: 14 right: 14 top: 10 bottom: 10}
                            spacing: 8
                            draw_bg.color: theme.color_surface_container_high
                            draw_bg.border_radius: 8.0

                            drawer_title := Label{
                                width: Fill
                                text: "Drawer (Enter: place, d/x: discard, u: restore, Tab/Esc: close)"
                                draw_text.color: theme.color_primary
                            }

                            drawer_list := OverlayList{
                                width: Fill
                                height: 260
                                empty_text: "(drawer is empty — press 'a' in Koma Mode to stow focused koma)"
                            }
                        }
                    }

                    notifications_overlay := View{
                        visible: false
                        new_batch: true
                        width: Fill
                        height: Fill
                        align: Align{x: 0.5 y: 0.14}
                        padding: Inset{top: 24 left: 16 right: 16 bottom: 16}

                        notifications_card := RoundedView{
                            width: 620
                            height: Fit
                            flow: Down
                            padding: Inset{left: 14 right: 14 top: 10 bottom: 10}
                            spacing: 8
                            draw_bg.color: theme.color_surface_container_high
                            draw_bg.border_radius: 8.0

                            notifications_title := Label{
                                width: Fill
                                text: "Notifications (Enter: jump to koma, r: toggle read, m/Esc: close)"
                                draw_text.color: theme.color_primary
                            }

                            notifications_list := OverlayList{
                                width: Fill
                                height: 260
                                empty_text: "(no notifications)"
                            }
                        }
                    }

                    status_overlay := View{
                        visible: false
                        new_batch: true
                        width: Fill
                        height: Fill
                        align: Align{x: 0.5 y: 0.14}
                        padding: Inset{top: 24 left: 16 right: 16 bottom: 16}

                        status_card := RoundedView{
                            width: 620
                            height: Fit
                            flow: Down
                            padding: Inset{left: 14 right: 14 top: 10 bottom: 10}
                            spacing: 8
                            draw_bg.color: theme.color_surface_container_high
                            draw_bg.border_radius: 8.0

                            status_title := Label{
                                width: Fill
                                text: "Status (Enter: jump to koma, g/Esc: close)"
                                draw_text.color: theme.color_primary
                            }

                            status_list := OverlayList{
                                width: Fill
                                height: 320
                                empty_text: "(no active program status)"
                            }
                        }
                    }

                    shortcuts_overlay := View{
                        visible: false
                        new_batch: true
                        width: Fill
                        height: Fill
                        align: Align{x: 0.5 y: 0.10}
                        padding: Inset{top: 24 left: 16 right: 16 bottom: 16}

                        shortcuts_card := RoundedView{
                            width: 620
                            height: Fit
                            flow: Down
                            padding: Inset{left: 14 right: 14 top: 10 bottom: 10}
                            spacing: 8
                            draw_bg.color: theme.color_surface_container_high
                            draw_bg.border_radius: 8.0

                            shortcuts_title := Label{
                                width: Fill
                                text: "Shortcuts (↑/↓: scroll, Esc: close)"
                                draw_text.color: theme.color_primary
                            }

                            shortcuts_search := TextInput{
                                width: Fill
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
