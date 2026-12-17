use crate::theme::{self, *};
use death_by_media::{
    arguments, engine,
    models::*,
    process::{self, Cancellation, ToolLocator},
    queue::Queue,
};
use eframe::egui::{self, Color32, RichText};
use std::{path::PathBuf, sync::mpsc, thread, time::Duration};

#[derive(Debug, Clone, Copy, PartialEq)]
enum Page {
    Convert,
    Queue,
    History,
    Download,
    Settings,
}
struct Staged {
    file: MediaFile,
    selected: bool,
    preview: Option<egui::TextureHandle>,
}
enum Imported {
    File(MediaFile, Option<egui::ColorImage>),
    Error(String),
    Finished,
}

pub struct MediaApp {
    queue: Queue,
    tools: ToolLocator,
    page: Page,
    staged: Vec<Staged>,
    options: ConversionOptions,
    download: ConversionOptions,
    url: String,
    destination: String,
    settings: AppSettings,
    error: String,
    queue_error: Option<String>,
    imports: Option<mpsc::Receiver<Imported>>,
    import_cancel: Cancellation,
    importing: bool,
    confirm_close: bool,
    allow_close: bool,
    smoke: bool,
    frames: u32,
    brand: egui::TextureHandle,
    download_name: String,
    tools_status: String,
    details: Option<String>,
}

const MB: f64 = 1_048_576.0;

impl MediaApp {
    pub fn new(cc: &eframe::CreationContext<'_>, queue: Queue, tools: ToolLocator) -> Self {
        let settings = queue.snapshot().state.settings;
        theme::setup(&cc.egui_ctx);
        let mut image = image::load_from_memory(include_bytes!("../assets/brand.png"))
            .expect("Valid brand asset")
            .to_rgba8();
        // White mark, tinted at draw time so it follows the accent and monochrome.
        theme::tint_mark(&mut image, 0xFFFFFF);
        let brand = cc.egui_ctx.load_texture(
            "brand",
            egui::ColorImage::from_rgba_unmultiplied(
                [image.width() as usize, image.height() as usize],
                image.as_raw(),
            ),
            egui::TextureOptions::LINEAR,
        );
        let mut app = Self {
            queue,
            tools,
            page: Page::Convert,
            staged: vec![],
            options: ConversionOptions::default(),
            download: ConversionOptions {
                kind: MediaKind::Download,
                ..Default::default()
            },
            url: String::new(),
            destination: settings.output_folder.clone(),
            settings,
            error: String::new(),
            queue_error: None,
            imports: None,
            import_cancel: Cancellation::default(),
            importing: false,
            confirm_close: false,
            allow_close: false,
            smoke: std::env::args().any(|s| s == "--smoke-test"),
            frames: 0,
            brand,
            download_name: "download".into(),
            tools_status: "Not checked".into(),
            details: None,
        };
        let paths = std::env::args_os()
            .skip(1)
            .map(PathBuf::from)
            .filter(|p| p.is_file())
            .collect();
        app.import_files(paths);
        app
    }
    fn tools(&self) -> ToolLocator {
        ToolLocator {
            override_folder: self.settings.tools_folder.clone(),
            ..self.tools.clone()
        }
    }
    fn result(&mut self, result: anyhow::Result<()>) {
        if let Err(error) = result {
            self.error = format!("{error:#}");
        }
    }
    fn import_files(&mut self, paths: Vec<PathBuf>) {
        if self.importing || paths.is_empty() {
            return;
        }
        self.importing = true;
        let tools = self.tools();
        let cancel = self.import_cancel.clone();
        let (tx, rx) = mpsc::channel();
        self.imports = Some(rx);
        thread::spawn(move || {
            for path in paths {
                if cancel.check().is_err() {
                    break;
                }
                let event = match engine::probe(&path, &tools, &cancel) {
                    Ok(file) => {
                        let preview = if file.has_video {
                            thumbnail(&file, &tools, &cancel)
                        } else {
                            None
                        };
                        Imported::File(file, preview)
                    }
                    Err(e) => Imported::Error(format!("{}\n{e:#}", path.display())),
                };
                if tx.send(event).is_err() {
                    return;
                }
            }
            let _ = tx.send(Imported::Finished);
        });
    }
    fn receive(&mut self, ctx: &egui::Context) {
        let events: Vec<_> = self
            .imports
            .as_ref()
            .map(|rx| rx.try_iter().collect())
            .unwrap_or_default();
        for event in events {
            match event {
                Imported::File(file, preview) => {
                    if !self.staged.iter().any(|s| {
                        arguments::path_key(&s.file.path) == arguments::path_key(&file.path)
                    }) {
                        let preview = preview.map(|image| {
                            ctx.load_texture(
                                file.path.to_string_lossy(),
                                image,
                                egui::TextureOptions::LINEAR,
                            )
                        });
                        self.staged.push(Staged {
                            file,
                            selected: true,
                            preview,
                        });
                    }
                }
                Imported::Error(error) => {
                    if !self.error.is_empty() {
                        self.error.push('\n');
                    }
                    self.error.push_str(&error);
                }
                Imported::Finished => {
                    self.imports = None;
                    self.importing = false;
                }
            }
        }
    }
    fn stage_jobs(&mut self, start: bool) -> anyhow::Result<()> {
        let mut reserved: Vec<_> = self
            .queue
            .snapshot()
            .state
            .jobs
            .iter()
            .map(|j| j.output.clone())
            .collect();
        let folder = (!self.settings.output_folder.trim().is_empty())
            .then(|| PathBuf::from(&self.settings.output_folder));
        let mut jobs = vec![];
        for staged in self.staged.iter().filter(|s| s.selected) {
            arguments::validate(&self.options, Some(&staged.file))?;
            let output = arguments::output_path(
                &staged.file.path,
                folder.as_deref(),
                &self.options.format,
                &reserved,
            )?;
            reserved.push(output.clone());
            jobs.push(ConversionJob::new(
                staged.file.path.to_string_lossy().into_owned(),
                staged.file.name.clone(),
                output,
                self.options.clone(),
                staged.file.duration,
            ));
        }
        anyhow::ensure!(!jobs.is_empty(), "Select at least one file.");
        self.queue.enqueue(jobs)?;
        self.staged.retain(|s| !s.selected);
        if start {
            self.queue.start();
            self.page = Page::Queue;
        }
        Ok(())
    }
    fn pick_files(&mut self) {
        if !self.importing
            && let Some(paths) = rfd::FileDialog::new()
                .set_title("Add media files")
                .pick_files()
        {
            self.import_files(paths);
        }
    }
    fn save_settings(&mut self) {
        let result = self.queue.settings(self.settings.clone());
        if result.is_err() {
            self.settings = self.queue.snapshot().state.settings;
        }
        self.result(result);
    }

    fn convert_page(&mut self, ui: &mut egui::Ui) {
        let mono = self.settings.monochrome;
        let area = ui.max_rect();
        let side = egui::Rect::from_min_max(egui::pos2(area.right() - 280.0, area.top()), area.max);
        let main = egui::Rect::from_min_max(area.min, egui::pos2(side.left(), area.bottom()));
        let footer = egui::Rect::from_min_max(egui::pos2(main.left(), main.bottom() - 48.0), main.max);
        let list = egui::Rect::from_min_max(
            main.min + egui::vec2(0.0, TOOLBAR),
            egui::pos2(main.right(), footer.top()),
        );

        // Files: toolbar, list or drop target.
        let selected = self.staged.iter().filter(|s| s.selected).count();
        theme::section(ui, main, "files-toolbar", egui::Margin::ZERO, |ui| {
            let meta = if self.staged.is_empty() {
                String::new()
            } else {
                format!("{} files · {selected} selected", self.staged.len())
            };
            theme::toolbar(ui, "Convert", &meta, mono, |ui| {
                if ui
                    .add_enabled(!self.importing, egui::Button::new("Add files…"))
                    .clicked()
                {
                    self.pick_files();
                }
                if !self.staged.is_empty() && theme::ghost(ui, egui::Button::new("Clear list")).clicked() {
                    self.staged.clear();
                }
                if self.importing {
                    ui.add(egui::Spinner::new().size(14.0).color(color(TEXT_2, mono)));
                    ui.label(faint("Reading files", mono));
                }
            });
        });
        theme::section(ui, list, "files", egui::Margin::ZERO, |ui| {
            if self.staged.is_empty() {
                self.drop_target(ui, list.shrink(16.0), mono);
            } else {
                self.file_table(ui, list, mono);
            }
        });

        // Action bar.
        ui.painter().rect_filled(footer, 0, color(BG_CHROME, mono));
        ui.painter().hline(footer.x_range(), footer.top() + 0.5, hairline(mono));
        theme::section(ui, footer, "actions", egui::Margin::symmetric(16, 0), |ui| {
            ui.set_height(48.0);
            ui.horizontal_centered(|ui| {
                ui.label(faint("Save to", mono));
                let label = if self.settings.output_folder.is_empty() {
                    "Same folder as source".to_string()
                } else {
                    self.settings.output_folder.clone()
                };
                let width = (footer.width() - 440.0).clamp(120.0, 360.0);
                if ui
                    .add_sized(
                        [width, ROW],
                        egui::Button::new(theme::with_icon('\u{E838}', &label, mono))
                        .truncate(),
                    )
                    .on_hover_text("Choose output folder")
                    .clicked()
                    && let Some(path) = rfd::FileDialog::new().pick_folder()
                {
                    self.settings.output_folder = path.to_string_lossy().into_owned();
                    self.save_settings();
                }
                if !self.settings.output_folder.is_empty()
                    && theme::icon_button(ui, '\u{E7A7}', "Use source folder", mono).clicked()
                {
                    self.settings.output_folder.clear();
                    self.save_settings();
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let enabled = selected > 0;
                    if ui
                        .add_enabled(enabled, theme::accent("Convert files", mono).min_size(egui::vec2(0.0, ROW)))
                        .clicked()
                    {
                        let result = self.stage_jobs(true);
                        self.result(result);
                    }
                    if ui
                        .add_enabled(enabled, egui::Button::new("Add to queue").min_size(egui::vec2(0.0, ROW)))
                        .clicked()
                    {
                        let result = self.stage_jobs(false);
                        self.result(result);
                    }
                    if enabled {
                        let bytes: u64 = self.staged.iter().filter(|s| s.selected).map(|s| s.file.size).sum();
                        ui.add_space(4.0);
                        ui.label(theme::mono(format!("{selected} files · {}", size(bytes)), mono).color(color(TEXT_3, mono)));
                    }
                });
            });
        });

        // Output settings panel.
        ui.painter().rect_filled(side, 0, color(BG_CHROME, mono));
        ui.painter().vline(side.left() + 0.5, side.y_range(), hairline(mono));
        theme::section(ui, side, "output-toolbar", egui::Margin::ZERO, |ui| {
            theme::toolbar(ui, "Output", "", mono, |_| {});
        });
        let body = egui::Rect::from_min_max(side.min + egui::vec2(1.0, TOOLBAR), side.max);
        theme::section(ui, body, "output-settings", egui::Margin::ZERO, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("output-options")
                .max_height(body.height())
                .show(ui, |ui| {
                    egui::Frame::NONE.inner_margin(16).show(ui, |ui| {
                        ui.set_width(body.width() - 32.0);
                        theme::field_label(ui, "Output type", mono);
                        let kinds = [
                            (MediaKind::Video, "Video"),
                            (MediaKind::Audio, "Audio"),
                            (MediaKind::Image, "Image"),
                        ];
                        if theme::segmented(ui, &mut self.options.kind, &kinds, mono) {
                            self.options.format = arguments::formats(self.options.kind)[0].into();
                        }
                        ui.add_space(16.0);
                        options_ui(ui, &mut self.options, "conversion", mono);
                    });
                });
        });
    }

    fn drop_target(&mut self, ui: &mut egui::Ui, rect: egui::Rect, mono: bool) {
        let hovering = ui.ctx().input(|i| !i.raw.hovered_files.is_empty());
        let response = ui.interact(rect, ui.id().with("drop"), egui::Sense::click());
        if hovering || response.hovered() {
            ui.painter().rect_filled(rect, 6, color(0x1F2024, mono));
        }
        let c = rect.shrink(0.5);
        ui.painter().add(egui::Shape::dashed_line(
            &[c.left_top(), c.right_top(), c.right_bottom(), c.left_bottom(), c.left_top()],
            egui::Stroke::new(1.0_f32, color(if hovering { ACCENT_INK } else { BORDER_STRONG }, mono)),
            4.0,
            4.0,
        ));
        ui.scope_builder(
            egui::UiBuilder::new().max_rect(egui::Rect::from_center_size(rect.center(), egui::vec2(rect.width(), 112.0))),
            |ui| {
                ui.vertical_centered(|ui| {
                    ui.label(theme::icon('\u{E898}', 20.0, mono));
                    ui.add_space(8.0);
                    ui.label("Drop video, audio or image files");
                    ui.label(faint("Files are read locally. Nothing converts until you start it", mono));
                    ui.add_space(12.0);
                    if ui.button("Browse files…").clicked() {
                        self.pick_files();
                    }
                });
            },
        );
        if response.clicked() {
            self.pick_files();
        }
    }

    fn file_table(&mut self, ui: &mut egui::Ui, list: egui::Rect, mono: bool) {
        const H: f32 = 36.0;
        // Right-aligned figure columns, measured from the row's right edge.
        let cols = [(240.0, "Resolution"), (184.0, "Length"), (112.0, "Size"), (48.0, "Output")];
        let header = egui::Rect::from_min_size(list.min, egui::vec2(list.width(), ROW));
        ui.painter().hline(header.x_range(), header.bottom() - 0.5, hairline(mono));
        let col = |x: f32| egui::pos2(x, header.center().y);
        let text = |p: egui::Pos2, s: &str, align| {
            ui.painter().text(p, align, s, egui::FontId::proportional(12.0), color(TEXT_3, mono));
        };
        text(col(list.left() + 100.0), "Name", egui::Align2::LEFT_CENTER);
        for (x, label) in cols {
            text(col(list.right() - x), label, egui::Align2::RIGHT_CENTER);
        }
        let rows = egui::Rect::from_min_max(egui::pos2(list.left(), header.bottom()), list.max);
        let format = self.options.format.clone();
        let mut remove = None;
        ui.scope_builder(egui::UiBuilder::new().max_rect(rows), |ui| {
            egui::ScrollArea::vertical()
                .id_salt("staging")
                .max_height(rows.height())
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for (index, staged) in self.staged.iter_mut().enumerate() {
                        let (row, hover) = ui.allocate_exact_size(egui::vec2(rows.width(), H), egui::Sense::hover());
                        if hover.hovered() {
                            ui.painter().rect_filled(row, 0, color(0x202125, mono));
                        }
                        ui.painter().hline(row.x_range(), row.bottom() - 0.5, hairline(mono));
                        let dim = !staged.selected;
                        let y = row.center().y;
                        ui.put(
                            egui::Rect::from_center_size(egui::pos2(row.left() + 28.0, y), egui::vec2(18.0, 18.0)),
                            egui::Checkbox::without_text(&mut staged.selected),
                        )
                        .on_hover_text("Include in conversion");
                        let thumb = egui::Rect::from_min_size(egui::pos2(row.left() + 48.0, y - 12.0), egui::vec2(40.0, 24.0));
                        if let Some(preview) = &staged.preview {
                            ui.put(thumb, egui::Image::new((preview.id(), thumb.size())).corner_radius(3).tint(if dim { Color32::from_gray(120) } else { Color32::WHITE }));
                        } else {
                            ui.painter().rect_filled(thumb, 3, color(SURFACE, mono));
                            ui.painter().text(
                                thumb.center(),
                                egui::Align2::CENTER_CENTER,
                                if staged.file.kind == MediaKind::Audio { '\u{E8D6}' } else { '\u{EB9F}' },
                                egui::FontId::new(14.0, egui::FontFamily::Name("icons".into())),
                                color(TEXT_3, mono),
                            );
                        }
                        let name_rect = egui::Rect::from_min_max(
                            egui::pos2(row.left() + 100.0, row.top()),
                            egui::pos2(row.right() - 316.0, row.bottom()),
                        );
                        ui.scope_builder(
                            egui::UiBuilder::new().max_rect(name_rect).layout(egui::Layout::left_to_right(egui::Align::Center)),
                            |ui| ui.add(egui::Label::new(RichText::new(&staged.file.name).color(color(if dim { TEXT_3 } else { TEXT }, mono))).truncate()),
                        )
                        .inner
                        .on_hover_text(staged.file.path.display().to_string());
                        let f = &staged.file;
                        let figures = [
                            if f.width > 0 { format!("{}×{}", f.width, f.height) } else { "–".into() },
                            if f.duration >= 0.5 { duration(f.duration) } else { "–".into() },
                            size(f.size),
                            format.clone(),
                        ];
                        for (i, ((x, _), figure)) in cols.iter().zip(figures).enumerate() {
                            let ink = if i == 3 && !dim { TEXT_2 } else { TEXT_3 };
                            ui.painter().text(egui::pos2(row.right() - x, y + 1.0), egui::Align2::RIGHT_CENTER, figure, egui::FontId::monospace(12.0), color(ink, mono));
                        }
                        let x = egui::Rect::from_center_size(egui::pos2(row.right() - 24.0, y), egui::vec2(24.0, 24.0));
                        if ui
                            .scope_builder(egui::UiBuilder::new().max_rect(x), |ui| theme::icon_button(ui, '\u{E711}', "Remove file", mono))
                            .inner
                            .clicked()
                        {
                            remove = Some(index);
                        }
                    }
                });
        });
        if let Some(index) = remove {
            self.staged.remove(index);
        }
    }

    fn jobs_page(&mut self, ui: &mut egui::Ui, history: bool) {
        let mono = self.settings.monochrome;
        let snapshot = self.queue.snapshot();
        let mut jobs: Vec<_> = snapshot.state.jobs.iter().filter(|j| j.status.terminal() == history).collect();
        if history {
            jobs.reverse();
        }
        let meta = if history {
            format!("{} records", jobs.len())
        } else {
            let state = match (snapshot.paused, snapshot.active) {
                (true, true) => "Pausing after current job",
                (true, false) => "Paused",
                (false, _) => "Running",
            };
            format!("{state} · {} waiting", jobs.iter().filter(|j| j.status == JobStatus::Queued).count())
        };
        theme::toolbar(ui, if history { "History" } else { "Queue" }, &meta, mono, |ui| {
            if history {
                if ui.add_enabled(!jobs.is_empty(), egui::Button::new("Clear history")).clicked() {
                    let result = self.queue.clear_history();
                    self.result(result);
                }
            } else if snapshot.paused {
                if ui.add(theme::accent("Start queue", mono)).clicked() {
                    self.queue.start();
                }
            } else if ui.button("Pause after current").clicked() {
                self.queue.pause();
            }
        });
        if jobs.is_empty() {
            if history {
                theme::empty(ui, '\u{E81C}', "No finished jobs", "Completed, failed and canceled conversions are listed here", mono);
            } else {
                theme::empty(ui, '\u{E8FD}', "Queue is empty", "Add files in Convert, then choose Add to queue", mono);
            }
            return;
        }
        egui::ScrollArea::vertical().id_salt("jobs").auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for job in jobs {
                let frame = egui::Frame::NONE.inner_margin(egui::Margin::symmetric(16, 8));
                let mut row = frame.begin(ui);
                {
                    let ui = &mut row.content_ui;
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let status = match job.status {
                            JobStatus::Completed => OK,
                            JobStatus::Failed => ERROR,
                            JobStatus::Running => ACCENT_INK,
                            JobStatus::Interrupted => WARN,
                            _ => TEXT_3,
                        };
                        let (dot, _) = ui.allocate_exact_size(egui::vec2(8.0, 20.0), egui::Sense::hover());
                        theme::dot(ui, dot.center(), status, mono);
                        ui.add_space(4.0);
                        let right = if history { 300.0 } else { 260.0 };
                        ui.vertical(|ui| {
                            ui.set_width((ui.available_width() - right).max(160.0));
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.add(egui::Label::new(&job.name).truncate());
                            let kind = format!("{:?} → {}", job.options.kind, job.options.format);
                            ui.add(egui::Label::new(theme::mono(format!("{kind}   {}", job.output.display()), mono).color(color(TEXT_3, mono))).truncate())
                                .on_hover_text(job.output.display().to_string());
                            if let Some(error) = &job.error {
                                ui.add(egui::Label::new(RichText::new(error.lines().next().unwrap_or(error)).size(12.0).color(color(ERROR, mono))).truncate());
                            }
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            // Fixed-width slots so status, time and actions line up across rows.
                            let slot = |ui: &mut egui::Ui, w: f32, f: &mut dyn FnMut(&mut egui::Ui)| {
                                ui.allocate_ui_with_layout(egui::vec2(w, 24.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    ui.set_min_width(w);
                                    f(ui)
                                });
                            };
                            if history {
                                slot(ui, 92.0, &mut |ui| {
                                    if job.status == JobStatus::Completed {
                                        if theme::ghost(ui, egui::Button::new("Open folder")).clicked() {
                                            open_folder(job.output.parent().unwrap());
                                        }
                                    } else if theme::ghost(ui, egui::Button::new("Retry")).clicked() {
                                        let result = self.queue.retry(job.id);
                                        self.result(result);
                                    }
                                });
                                slot(ui, 60.0, &mut |ui| {
                                    if theme::ghost(ui, egui::Button::new("Details")).clicked() {
                                        self.details = Some(format!(
                                            "{}\n{:?} → {}\n{}\n\n{}",
                                            job.name,
                                            job.options.kind,
                                            job.options.format,
                                            job.output.display(),
                                            job.error.as_deref().unwrap_or("Completed successfully.")
                                        ));
                                    }
                                });
                                slot(ui, 104.0, &mut |ui| {
                                    if let Some(time) = job.finished_at {
                                        ui.label(theme::mono(time.with_timezone(&chrono::Local).format("%d %b %H:%M").to_string(), mono).color(color(TEXT_3, mono)));
                                    }
                                });
                                slot(ui, 76.0, &mut |ui| {
                                    ui.label(RichText::new(format!("{:?}", job.status)).size(12.0).color(color(status, mono)));
                                });
                            } else {
                                slot(ui, 60.0, &mut |ui| {
                                    if theme::ghost(ui, egui::Button::new("Cancel")).clicked() {
                                        let result = self.queue.cancel(job.id);
                                        self.result(result);
                                    }
                                });
                                let running = job.status == JobStatus::Running;
                                slot(ui, 56.0, &mut |ui| {
                                    ui.label(theme::mono(if running { format!("{:.0}%", job.progress) } else { "Waiting".into() }, mono).color(color(if running { TEXT } else { TEXT_3 }, mono)));
                                });
                                if running {
                                    let (bar, _) = ui.allocate_exact_size(egui::vec2(140.0, 4.0), egui::Sense::hover());
                                    ui.painter().rect_filled(bar, 2, color(SURFACE_ACTIVE, mono));
                                    let mut fill = bar;
                                    fill.set_width(bar.width() * (job.progress / 100.0).clamp(0.0, 1.0) as f32);
                                    ui.painter().rect_filled(fill, 2, color(ACCENT_INK, mono));
                                }
                            }
                        });
                    });
                }
                let rect = row.content_ui.min_rect().expand2(egui::vec2(16.0, 8.0));
                if ui.rect_contains_pointer(rect) {
                    row.frame.fill = color(0x202125, mono);
                }
                row.end(ui);
                ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, hairline(mono));
            }
        });
    }

    fn add_download(&mut self, start: bool) -> anyhow::Result<()> {
        arguments::validate_url(self.url.trim())?;
        anyhow::ensure!(
            !self.destination.trim().is_empty(),
            "Choose a download folder."
        );
        let name = self.download_name.trim();
        anyhow::ensure!(
            !name.is_empty()
                && name != "."
                && name != ".."
                && !name
                    .chars()
                    .any(|c| c.is_control() || "/\\:*?\"<>|".contains(c)),
            "Choose a filename without path separators or special characters."
        );
        let folder = PathBuf::from(&self.destination);
        let reserved = self
            .queue
            .snapshot()
            .state
            .jobs
            .iter()
            .map(|j| j.output.clone())
            .collect::<Vec<_>>();
        let output = arguments::output_path(
            &folder.join(name),
            Some(&folder),
            &self.download.format,
            &reserved,
        )?;
        self.queue.enqueue(vec![ConversionJob::new(
            self.url.trim().into(),
            name.into(),
            output,
            self.download.clone(),
            0.0,
        )])?;
        self.url.clear();
        if start {
            self.queue.start();
            self.page = Page::Queue;
        }
        Ok(())
    }

    fn download_page(&mut self, ui: &mut egui::Ui) {
        let mono = self.settings.monochrome;
        theme::toolbar(ui, "Download", "One link per job, through the same queue", mono, |_| {});
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            egui::Frame::NONE.inner_margin(egui::Margin::same(16)).show(ui, |ui| {
                ui.set_max_width(600.0);
                theme::panel(mono).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    theme::field_label(ui, "Video link", mono);
                    ui.add(text_field(&mut self.url).hint_text(faint("https://", mono)));
                    ui.add_space(12.0);
                    theme::field_label(ui, "File name", mono);
                    ui.add(text_field(&mut self.download_name));
                    ui.label(faint("The extension is added. A free name is picked if this one is taken.", mono));
                    ui.add_space(12.0);
                    ui.columns(2, |columns| {
                        let formats: Vec<_> = arguments::formats(MediaKind::Download).iter().map(|s| ((*s).to_string(), *s)).collect();
                        theme::choice(&mut columns[0], "download-format", "Format", &mut self.download.format, &formats, mono);
                        if self.download.format == "mp3" {
                            theme::choice(&mut columns[1], "download-bitrate", "Audio bitrate", &mut self.download.audio_bitrate, &[(320, "320 kbps"), (192, "192 kbps"), (128, "128 kbps"), (96, "96 kbps")], mono);
                        } else {
                            theme::choice(&mut columns[1], "download-resolution", "Maximum resolution", &mut self.download.height, &[(0, "Best available"), (2160, "4K"), (1080, "1080p"), (720, "720p")], mono);
                        }
                    });
                    theme::field_label(ui, "Save to", mono);
                    let folder = if self.destination.is_empty() { "Choose a folder…".to_string() } else { self.destination.clone() };
                    if ui
                        .add_sized([ui.available_width(), ROW], egui::Button::new(theme::with_icon('\u{E838}', &folder, mono)).truncate())
                        .clicked()
                        && let Some(path) = rfd::FileDialog::new().pick_folder()
                    {
                        self.destination = path.to_string_lossy().into_owned();
                    }
                    ui.add_space(16.0);
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.add(theme::accent("Download now", mono).min_size(egui::vec2(0.0, ROW))).clicked() {
                                let result = self.add_download(true);
                                self.result(result);
                            }
                            if ui.add(egui::Button::new("Add to queue").min_size(egui::vec2(0.0, ROW))).clicked() {
                                let result = self.add_download(false);
                                self.result(result);
                            }
                        });
                    });
                });
                ui.add_space(12.0);
                ui.label(faint("Downloads need a connection and run through yt-dlp. Local conversions work offline.", mono));
            });
        });
    }

    fn settings_page(&mut self, ui: &mut egui::Ui) {
        let mono = self.settings.monochrome;
        theme::toolbar(ui, "Settings", concat!("Version ", env!("CARGO_PKG_VERSION")), mono, |_| {});
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            egui::Frame::NONE.inner_margin(egui::Margin::same(16)).show(ui, |ui| {
                ui.set_max_width(680.0);
                group(ui, "Appearance", mono, |ui| {
                    setting_row(ui, "Monochrome", "Gray surfaces and accents. Thumbnails keep their color.", mono, |ui| {
                        if toggle(ui, &mut self.settings.monochrome, mono).changed() {
                            self.save_settings();
                        }
                    });
                });
                group(ui, "Media tools", mono, |ui| {
                    let folder = if self.settings.tools_folder.is_empty() { "Bundled with the app".to_string() } else { self.settings.tools_folder.clone() };
                    setting_row(ui, "Tools folder", &folder, mono, |ui| {
                        if !self.settings.tools_folder.is_empty() && ui.button("Use bundled").clicked() {
                            self.settings.tools_folder.clear();
                            self.save_settings();
                        }
                        if ui.button("Choose…").clicked() && let Some(path) = rfd::FileDialog::new().pick_folder() {
                            self.settings.tools_folder = path.to_string_lossy().into_owned();
                            self.save_settings();
                        }
                    });
                    divider(ui, mono);
                    setting_row(ui, "Check tools", "FFmpeg and ffprobe convert files. yt-dlp and Deno handle links.", mono, |ui| {
                        if ui.button("Check").clicked() {
                            let tools = self.tools();
                            self.tools_status = ["ffmpeg", "ffprobe", "yt-dlp", "deno"]
                                .iter()
                                .map(|name| match tools.find(name) {
                                    Ok(path) => format!("{name:<8} {}", path.display()),
                                    Err(e) => format!("{e:#}"),
                                })
                                .collect::<Vec<_>>()
                                .join("\n");
                        }
                    });
                    ui.add_space(4.0);
                    ui.label(theme::mono(&self.tools_status, mono));
                });
                group(ui, "Queue and history", mono, |ui| {
                    setting_row(ui, "Data folder", "Waiting jobs survive a restart. Closing interrupts the running job; retry it from History.", mono, |ui| {
                        if ui.button("Open").clicked() {
                            open_folder(self.queue.data_folder());
                        }
                    });
                    divider(ui, mono);
                    setting_row(ui, "Import from the C# app", "Reads its state.json without changing it. The queue and history here must be empty.", mono, |ui| {
                        if ui.button("Import…").clicked()
                            && let Some(path) = rfd::FileDialog::new().add_filter("Saved state", &["json"]).pick_file()
                        {
                            let result = self.queue.import(&path);
                            if result.is_ok() {
                                self.settings = self.queue.snapshot().state.settings;
                            }
                            self.result(result);
                        }
                    });
                });
                ui.label(faint("Source files are never modified, and existing output files are never overwritten", mono));
            });
        });
    }

    fn title_bar(&mut self, ctx: &egui::Context) {
        let mono = self.settings.monochrome;
        egui::TopBottomPanel::top("titlebar")
            .exact_height(34.0)
            .show_separator_line(false)
            .frame(egui::Frame::NONE.fill(color(BG_CHROME, mono)))
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, hairline(mono));
                let drag = egui::Rect::from_min_max(rect.left_top(), egui::pos2(rect.right() - 138.0, rect.bottom()));
                let response = ui.interact(drag, ui.id().with("drag"), egui::Sense::click_and_drag());
                if response.drag_started() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
                if response.double_clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!ctx.input(|i| i.viewport().maximized.unwrap_or(false))));
                }
                let mark = egui::Rect::from_center_size(egui::pos2(rect.left() + 20.0, rect.center().y), egui::vec2(16.0, 16.0));
                ui.painter().image(
                    self.brand.id(),
                    mark,
                    egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                    color(ACCENT_INK, mono),
                );
                ui.painter().text(
                    egui::pos2(rect.left() + 36.0, rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    "Death By Media",
                    egui::FontId::proportional(13.0),
                    color(TEXT_2, mono),
                );
                ui.scope_builder(
                    egui::UiBuilder::new().max_rect(egui::Rect::from_min_max(egui::pos2(rect.right() - 138.0, rect.top()), rect.right_bottom())),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        ui.horizontal(|ui| {
                            for (glyph, tooltip, command) in [
                                ('\u{E921}', "Minimize", egui::ViewportCommand::Minimized(true)),
                                ('\u{E922}', "Maximize / restore", egui::ViewportCommand::Maximized(!ctx.input(|i| i.viewport().maximized.unwrap_or(false)))),
                                ('\u{E8BB}', "Close", egui::ViewportCommand::Close),
                            ] {
                                let response = ui
                                    .scope(|ui| {
                                        let widgets = &mut ui.visuals_mut().widgets;
                                        for state in [&mut widgets.inactive, &mut widgets.hovered, &mut widgets.active] {
                                            state.bg_stroke = egui::Stroke::NONE;
                                            state.corner_radius = egui::CornerRadius::ZERO;
                                            state.expansion = 0.0;
                                        }
                                        widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
                                        widgets.inactive.fg_stroke.color = color(TEXT_2, mono);
                                        let close = glyph == '\u{E8BB}';
                                        widgets.hovered.weak_bg_fill = if close { theme::color(0xC42B1C, false) } else { color(SURFACE_HOVER, mono) };
                                        widgets.active.weak_bg_fill = if close { theme::color(0xA52517, false) } else { color(SURFACE_ACTIVE, mono) };
                                        widgets.hovered.fg_stroke.color = Color32::WHITE;
                                        widgets.active.fg_stroke.color = Color32::WHITE;
                                        ui.add_sized(
                                            [46.0, 34.0],
                                            egui::Button::new(RichText::new(glyph.to_string()).font(egui::FontId::new(10.0, egui::FontFamily::Name("icons".into())))),
                                        )
                                        .on_hover_text(tooltip)
                                    })
                                    .inner;
                                if response.clicked() {
                                    ctx.send_viewport_cmd(command);
                                }
                            }
                        });
                    },
                );
            });
    }

    fn status_bar(&self, ctx: &egui::Context, snapshot: &death_by_media::queue::Snapshot) {
        let mono = self.settings.monochrome;
        egui::TopBottomPanel::bottom("statusbar")
            .exact_height(24.0)
            .show_separator_line(false)
            .frame(egui::Frame::NONE.fill(color(BG_CHROME, mono)))
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                ui.painter().hline(rect.x_range(), rect.top() + 0.5, hairline(mono));
                let jobs = &snapshot.state.jobs;
                let waiting = jobs.iter().filter(|j| j.status == JobStatus::Queued).count();
                let (hex, text) = if let Some(job) = jobs.iter().find(|j| j.status == JobStatus::Running) {
                    let more = if waiting > 0 { format!(" · {waiting} waiting") } else { String::new() };
                    (OK, format!("Converting {} · {:.0}%{more}", job.name, job.progress))
                } else if waiting > 0 && snapshot.paused {
                    (WARN, format!("Queue paused · {waiting} waiting"))
                } else if waiting > 0 {
                    (OK, format!("{waiting} waiting"))
                } else {
                    (TEXT_3, "Queue idle".to_string())
                };
                theme::dot(ui, egui::pos2(rect.left() + 14.0, rect.center().y), hex, mono);
                let font = egui::FontId::proportional(12.0);
                ui.painter().text(egui::pos2(rect.left() + 24.0, rect.center().y), egui::Align2::LEFT_CENTER, text, font.clone(), color(TEXT_2, mono));
                ui.painter().text(
                    egui::pos2(rect.right() - 12.0, rect.center().y),
                    egui::Align2::RIGHT_CENTER,
                    "Files stay on this device",
                    font,
                    color(TEXT_3, mono),
                );
            });
    }

    fn navigation(&mut self, ctx: &egui::Context, waiting: usize) {
        let mono = self.settings.monochrome;
        egui::SidePanel::left("navigation")
            .exact_width(200.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(egui::Frame::NONE.fill(color(BG_CHROME, mono)))
            .show(ctx, |ui| {
                let rect = ui.max_rect();
                ui.painter().vline(rect.right() - 0.5, rect.y_range(), hairline(mono));
                ui.scope_builder(egui::UiBuilder::new().max_rect(rect.shrink(8.0)), |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    for (page, title, glyph) in [
                        (Page::Convert, "Convert", '\u{E8AB}'),
                        (Page::Queue, "Queue", '\u{E8FD}'),
                        (Page::History, "History", '\u{E81C}'),
                        (Page::Download, "Download", '\u{E896}'),
                    ] {
                        self.nav_item(ui, page, title, glyph, waiting, mono);
                    }
                });
                let bottom = egui::Rect::from_min_max(egui::pos2(rect.left() + 8.0, rect.bottom() - 8.0 - ROW), rect.max - egui::vec2(8.0, 8.0));
                ui.scope_builder(egui::UiBuilder::new().max_rect(bottom), |ui| {
                    self.nav_item(ui, Page::Settings, "Settings", '\u{E713}', waiting, mono);
                });
            });
    }

    fn nav_item(&mut self, ui: &mut egui::Ui, page: Page, title: &str, glyph: char, waiting: usize, mono: bool) {
        let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW), egui::Sense::click());
        let active = self.page == page;
        if active {
            ui.painter().rect(rect, 4, color(SURFACE, mono), egui::Stroke::new(1.0_f32, color(BORDER_STRONG, mono)), egui::StrokeKind::Inside);
        } else if response.hovered() {
            ui.painter().rect_filled(rect, 4, color(0x1F2023, mono));
        }
        if response.clicked() {
            self.page = page;
        }
        let ink = color(if active { TEXT } else { TEXT_2 }, mono);
        ui.painter().text(
            rect.left_center() + egui::vec2(10.0, 0.0),
            egui::Align2::LEFT_CENTER,
            glyph.to_string(),
            egui::FontId::new(14.0, egui::FontFamily::Name("icons".into())),
            ink,
        );
        ui.painter().text(rect.left_center() + egui::vec2(34.0, 0.0), egui::Align2::LEFT_CENTER, title, egui::FontId::proportional(13.0), ink);
        if page == Page::Queue && waiting > 0 {
            ui.painter().text(
                rect.right_center() + egui::vec2(-10.0, 1.0),
                egui::Align2::RIGHT_CENTER,
                waiting.to_string(),
                egui::FontId::monospace(12.0),
                color(TEXT_3, mono),
            );
        }
        response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, active, title));
    }
}

impl eframe::App for MediaApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.receive(ctx);
        if self.smoke {
            if self.importing {
                self.frames = 0;
            }
            for event in ctx.input(|i| i.events.clone()) {
                if let egui::Event::Screenshot { image, user_data, .. } = event {
                    let name = user_data
                        .data
                        .as_ref()
                        .and_then(|d| d.downcast_ref::<String>())
                        .cloned()
                        .unwrap_or_else(|| "page".into());
                    let bytes: Vec<_> = image.pixels.iter().flat_map(|pixel| pixel.to_array()).collect();
                    if let Err(e) = image::save_buffer(
                        self.queue.data_folder().join(format!("{name}.png")),
                        &bytes,
                        image.size[0] as u32,
                        image.size[1] as u32,
                        image::ColorType::Rgba8,
                    ) {
                        self.error = format!("Screenshot failed: {e}");
                    }
                }
            }
            self.page = [Page::Convert, Page::Queue, Page::History, Page::Download, Page::Settings][(self.frames / 4).min(4) as usize];
        }
        let mono = self.settings.monochrome;
        theme::apply(ctx, mono);
        let snapshot = self.queue.snapshot();
        if snapshot.error != self.queue_error {
            self.queue_error = snapshot.error.clone();
            if let Some(error) = snapshot.error.clone() {
                self.error = error;
            }
        }
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_close {
            if snapshot.active {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.confirm_close = true;
            } else {
                self.import_cancel.cancel();
                let result = self.queue.close();
                if result.is_err() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                    self.result(result);
                }
            }
        }
        let dropped = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect::<Vec<_>>());
        if !dropped.is_empty() {
            self.import_files(dropped);
            self.page = Page::Convert;
        }
        self.title_bar(ctx);
        if !self.error.is_empty() {
            egui::TopBottomPanel::top("alert")
                .exact_height(32.0)
                .show_separator_line(false)
                .frame(egui::Frame::NONE.fill(color(0x2A1C1E, mono)).inner_margin(egui::Margin::symmetric(12, 0)))
                .show(ctx, |ui| {
                    let rect = ui.max_rect().expand2(egui::vec2(12.0, 0.0));
                    ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, egui::Stroke::new(1.0_f32, color(0x4A2B2E, mono)));
                    ui.horizontal_centered(|ui| {
                        ui.label(theme::icon('\u{E783}', 14.0, mono).color(color(ERROR, mono)));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if theme::icon_button(ui, '\u{E711}', "Dismiss", mono).clicked() {
                                self.error.clear();
                            }
                            if theme::ghost(ui, egui::Button::new("Details")).clicked() {
                                self.details = Some(self.error.clone());
                            }
                            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                ui.add(egui::Label::new(self.error.lines().next().unwrap_or(&self.error)).truncate());
                            });
                        });
                    });
                });
        }
        self.status_bar(ctx, &snapshot);
        self.navigation(ctx, snapshot.state.jobs.iter().filter(|j| !j.status.terminal()).count());
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(color(BG_CONTENT, mono)))
            .show(ctx, |ui| match self.page {
                Page::Convert => self.convert_page(ui),
                Page::Queue => self.jobs_page(ui, false),
                Page::History => self.jobs_page(ui, true),
                Page::Download => self.download_page(ui),
                Page::Settings => self.settings_page(ui),
            });
        if let Some(details) = self.details.clone() {
            egui::Window::new(theme::semibold("Details", 13.0))
                .collapsible(false)
                .default_width(560.0)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    egui::Frame::NONE
                        .fill(color(0x131416, mono))
                        .corner_radius(4)
                        .inner_margin(8)
                        .show(ui, |ui| {
                            egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(theme::mono(&details, mono).color(color(TEXT, mono)));
                            });
                        });
                    ui.add_space(8.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Close").clicked() {
                            self.details = None;
                        }
                        if ui.button("Copy").clicked() {
                            ctx.copy_text(details.clone());
                        }
                    });
                });
        }
        if self.confirm_close {
            egui::Window::new(theme::semibold("Close while converting?", 13.0))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    theme::muted(ui, "The running job stops. Waiting jobs stay saved and paused.", mono);
                    ui.add_space(12.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(theme::accent("Interrupt and close", mono)).clicked() {
                            self.import_cancel.cancel();
                            let result = self.queue.close();
                            if result.is_ok() {
                                self.allow_close = true;
                                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            } else {
                                self.confirm_close = false;
                                self.result(result);
                            }
                        }
                        if ui.button("Keep converting").clicked() {
                            self.confirm_close = false;
                        }
                    });
                });
        }
        if self.smoke && !self.importing && self.frames % 4 == 1 && self.frames < 20 {
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::new(format!("{:?}", self.page))));
        }
        self.frames += 1;
        if self.smoke && self.frames >= 22 {
            let _ = std::fs::write(self.queue.data_folder().join("gui-smoke.txt"), "Desktop rendered all five pages successfully.");
            self.allow_close = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        ctx.request_repaint_after(Duration::from_millis(150));
    }
}

fn duration(seconds: f64) -> String {
    let s = seconds.max(0.0).round() as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

fn text_field(value: &mut String) -> egui::TextEdit<'_> {
    egui::TextEdit::singleline(value)
        .desired_width(f32::INFINITY)
        .margin(egui::Margin::symmetric(8, 6))
}

/// Settings group: quiet title above a bordered panel.
fn group(ui: &mut egui::Ui, title: &str, mono: bool, contents: impl FnOnce(&mut egui::Ui)) {
    ui.label(RichText::new(title).size(12.0).color(color(TEXT_2, mono)));
    ui.add_space(4.0);
    theme::panel(mono).inner_margin(egui::Margin::symmetric(16, 12)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        contents(ui);
    });
    ui.add_space(20.0);
}

fn setting_row(ui: &mut egui::Ui, title: &str, description: &str, mono: bool, controls: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_width((ui.available_width() - 200.0).max(200.0));
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(title);
            ui.add(egui::Label::new(faint(description, mono)).wrap());
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), controls);
    });
}

fn divider(ui: &mut egui::Ui, mono: bool) {
    ui.add_space(8.0);
    let r = ui.available_rect_before_wrap();
    ui.painter().hline(r.x_range(), r.top(), hairline(mono));
    ui.add_space(9.0);
}

fn toggle(ui: &mut egui::Ui, value: &mut bool, mono: bool) -> egui::Response {
    let (rect, mut response) = ui.allocate_exact_size(egui::vec2(28.0, 16.0), egui::Sense::click());
    if response.clicked() {
        *value = !*value;
        response.mark_changed();
    }
    let on = *value;
    ui.painter().rect(
        rect,
        8,
        color(if on { ACCENT } else { SURFACE_ACTIVE }, mono),
        egui::Stroke::new(1.0_f32, color(if on { 0x3F7BE6 } else { 0x4A4D55 }, mono)),
        egui::StrokeKind::Inside,
    );
    let x = if on { rect.right() - 8.0 } else { rect.left() + 8.0 };
    ui.painter().circle_filled(egui::pos2(x, rect.center().y), 5.0, if on { Color32::WHITE } else { color(TEXT_2, mono) });
    if response.has_focus() {
        ui.painter().rect_stroke(rect.expand(2.0), 10, egui::Stroke::new(1.0_f32, color(ACCENT_INK, mono)), egui::StrokeKind::Outside);
    }
    response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, on, "Toggle switch"));
    response
}

fn options_ui(ui: &mut egui::Ui, o: &mut ConversionOptions, id: &str, mono: bool) {
    let note = |ui: &mut egui::Ui, text: &str| {
        ui.add_space(-8.0);
        ui.add(egui::Label::new(faint(text, mono)).wrap());
        ui.add_space(12.0);
    };
    ui.push_id(id, |ui| {
        let previous = o.format.clone();
        let formats: Vec<_> = arguments::formats(o.kind).iter().map(|s| ((*s).to_string(), *s)).collect();
        theme::choice(ui, "format", "Format", &mut o.format, &formats, mono);
        if o.kind == MediaKind::Video && o.format == "gif" && previous != "gif" {
            o.width = 480;
            o.fps = 15;
        }
        if o.kind == MediaKind::Video && o.format != "gif" {
            if !arguments::codecs(&o.format).contains(&o.codec.as_str()) {
                o.codec = arguments::codecs(&o.format)[0].into();
            }
            let codecs: Vec<_> = arguments::codecs(&o.format)
                .iter()
                .map(|s| ((*s).to_string(), match *s { "libx264" => "H.264 · compatible", "libx265" => "H.265 · smaller file", "libvpx-vp9" => "VP9", "mpeg4" => "MPEG-4", _ => *s }))
                .collect();
            theme::choice(ui, "codec", "Video codec", &mut o.codec, &codecs, mono);
            theme::choice(ui, "resolution", "Resolution", &mut o.width, &[(0, "Original"), (3840, "4K · 3840 px"), (1920, "1080p · 1920 px"), (1280, "720p · 1280 px"), (854, "480p · 854 px")], mono);
            theme::choice(ui, "quality", "Quality", &mut o.crf, &[(20, "High"), (23, "Balanced"), (28, "Smaller file")], mono);
        }
        if o.kind == MediaKind::Video && o.format == "gif" {
            note(ui, "Loops the whole video without sound. Smaller widths and fewer frames make smaller files.");
            theme::choice(ui, "gif-width", "Width", &mut o.width, &[(0, "Original"), (320, "320 px"), (480, "480 px"), (640, "640 px"), (960, "960 px")], mono);
            note(ui, "Height follows the aspect ratio");
            theme::choice(ui, "gif-fps", "Frame rate", &mut o.fps, &[(10, "10 fps · smaller file"), (15, "15 fps · balanced"), (20, "20 fps"), (25, "25 fps"), (30, "30 fps · smoother")], mono);
        }
        if o.kind == MediaKind::Image {
            note(ui, "Animated images export their first frame");
            for (label, value, min, max) in [
                ("Quality · 1 to 100", &mut o.image_quality, 1, 100),
                ("Width · 0 keeps the original", &mut o.width, 0, 16384),
                ("Height · 0 keeps the aspect ratio", &mut o.height, 0, 16384),
            ] {
                theme::field_label(ui, label, mono);
                ui.add_sized([ui.available_width(), ROW], egui::DragValue::new(value).range(min..=max));
                ui.add_space(12.0);
            }
        }
        if o.kind != MediaKind::Image && o.format != "gif" {
            divider(ui, mono);
            ui.add_space(4.0);
            if matches!(o.format.as_str(), "flac" | "wav") {
                theme::field_label(ui, "Audio bitrate", mono);
                ui.label("Automatic · lossless");
                ui.add_space(12.0);
            } else {
                theme::choice(ui, "bitrate", "Audio bitrate", &mut o.audio_bitrate, &[(320, "320 kbps"), (192, "192 kbps"), (128, "128 kbps"), (96, "96 kbps")], mono);
            }
            note(ui, match o.format.as_str() {
                "mp4" | "mov" | "mkv" | "flv" => "Encoded as AAC",
                "webm" => "Encoded as Opus",
                "avi" => "Encoded as MP3",
                _ => "Extracts or converts the audio track",
            });
            if o.kind == MediaKind::Video {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label("Hardware decoding");
                        ui.label(faint("Uses a compatible GPU when present", mono));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        toggle(ui, &mut o.hardware_acceleration, mono);
                    });
                });
                ui.add_space(12.0);
            }
            egui::CollapsingHeader::new(RichText::new("Advanced").color(color(TEXT_2, mono)))
                .icon(move |ui, openness, response| theme::chevron(ui.painter(), response.rect.center(), openness, color(TEXT_2, mono))).show(ui, |ui| {
                ui.add_space(4.0);
                if o.kind == MediaKind::Video {
                    theme::choice(ui, "speed", "Encoding speed", &mut o.preset, &[("fast".into(), "Fast"), ("medium".into(), "Balanced"), ("slow".into(), "Slow · smaller file")], mono);
                    theme::choice(ui, "fps", "Frame rate", &mut o.fps, &[(0, "Original"), (24, "24 fps"), (30, "30 fps"), (60, "60 fps")], mono);
                }
                theme::choice(ui, "sample", "Audio sample rate", &mut o.sample_rate, &[(0, "Original"), (48000, "48 kHz"), (44100, "44.1 kHz")], mono);
            });
        }
    });
}

fn open_folder(path: &std::path::Path) {
    #[cfg(windows)]
    {
        let _ = process::command("explorer.exe").arg(path).spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = process::command("xdg-open").arg(path).spawn();
    }
}

fn thumbnail(file: &MediaFile, tools: &ToolLocator, cancel: &Cancellation) -> Option<egui::ColorImage> {
    let temporary = tempfile::tempdir().ok()?;
    let path = temporary.path().join("preview.png");
    let args = [
        "-hide_banner",
        "-nostdin",
        "-loglevel",
        "error",
        "-i",
        &file.path.to_string_lossy(),
        "-frames:v",
        "1",
        "-vf",
        "scale=80:48:force_original_aspect_ratio=increase,crop=80:48",
        &path.to_string_lossy(),
    ]
    .map(str::to_string)
    .to_vec();
    let result = process::run(&tools.find("ffmpeg").ok()?, &args, cancel, Some(Duration::from_secs(10)), |_| {}).ok()?;
    if result.code != 0 {
        return None;
    }
    let image = image::open(path).ok()?.to_rgba8();
    Some(egui::ColorImage::from_rgba_unmultiplied([image.width() as usize, image.height() as usize], image.as_raw()))
}

fn size(bytes: u64) -> String {
    if bytes < 1_048_576 {
        format!("{} KB", bytes.div_ceil(1024))
    } else {
        format!("{:.1} MB", bytes as f64 / MB)
    }
}
