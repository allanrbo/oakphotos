mod decode;
mod scan;
mod settings;
mod trash_ops;

use iced::futures::SinkExt;
use iced::keyboard::{Key, key};
use iced::mouse;
use iced::widget::{
    button, canvas, column, container, image, pick_list, progress_bar, row, scrollable, slider,
    space, text,
};
use iced::{Color, ContentFit, Element, Fill, Point, Rectangle, Size, Task, Theme, window};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn main() -> iced::Result {
    let settings_path = settings::path();
    let settings = match &settings_path {
        Some(path) => settings::Settings::load(path).unwrap_or_else(|error| {
            eprintln!("Could not load settings from {}: {error}", path.display());
            settings::Settings::default()
        }),
        None => {
            eprintln!("Could not locate the settings directory");
            settings::Settings::default()
        }
    };
    iced::application(
        move || App::new(settings, settings_path.clone()),
        App::update,
        App::view,
    )
    .title("OakPhotos")
    .theme(app_theme)
    .subscription(App::subscription)
    .window(iced::window::Settings {
        size: settings.window_size,
        position: iced::window::Position::Centered,
        ..iced::window::Settings::default()
    })
    .run()
}

fn app_theme(_app: &App) -> Theme {
    Theme::custom(
        "OakPhotos",
        iced::theme::Palette {
            background: Color::from_rgb8(44, 43, 43),
            text: Color::from_rgb8(197, 197, 197),
            primary: Color::from_rgb8(183, 178, 151),
            ..iced::theme::Palette::DARK
        },
    )
}

#[derive(Debug)]
struct App {
    settings_path: Option<PathBuf>,
    photos: Vec<scan::Photo>,
    sort_by: scan::SortBy,
    descending: bool,
    loaded: HashMap<usize, LoadedPhoto>,
    loading: HashSet<(usize, u64)>,
    failed: HashSet<usize>,
    selected: Option<usize>,
    full_view: bool,
    fullscreen: bool,
    displayed_photo: Option<DisplayedPhoto>,
    roots: Vec<PathBuf>,
    scan: Option<iced::task::Handle>,
    scan_progress: f32,
    scan_generation: u64,
    directory_drop: DirectoryDrop,
    trash_busy: bool,
    undo: Vec<trash_ops::UndoItem>,
    status: String,
    scroll: f32,
    cell_width: f32,
    viewport: Size,
    windowed_size: Size,
    generation: u64,
}

#[derive(Debug, Clone)]
struct LoadedPhoto {
    handle: iced::widget::image::Handle,
    width: u32,
    height: u32,
}

#[derive(Debug, Clone, PartialEq)]
struct DisplayedPhoto {
    generation: u64,
    path: PathBuf,
    allocation: image::Allocation,
}

#[derive(Debug, Default)]
struct DirectoryDrop {
    roots: Vec<PathBuf>,
    started: bool,
}

impl DirectoryDrop {
    fn hover(&mut self, path: PathBuf) {
        // The first hover after a completed drop begins a new gesture.
        if self.started {
            self.roots.clear();
            self.started = false;
        }
        if !self.roots.contains(&path) {
            self.roots.push(path);
        }
    }

    fn drop(&mut self, path: PathBuf) -> Option<Vec<PathBuf>> {
        if self.started {
            return None;
        }
        if !self.roots.contains(&path) {
            self.roots.push(path);
        }
        self.started = true;
        Some(self.roots.clone())
    }

    fn leave(&mut self) {
        self.roots.clear();
        self.started = false;
    }
}

#[derive(Debug, Clone)]
enum Message {
    ScanProgress(u64, f32),
    Scanned(u64, Result<scan::Collection, String>),
    Decoded(usize, u64, Result<decode::DecodedPhoto, String>),
    PhotoReady(usize, u64, image::Allocation),
    Deleted(PathBuf, Result<trash_ops::DeleteOutcome, String>),
    Restored(PathBuf, Option<scan::Photo>),
    RestoreFailed(trash_ops::UndoItem, String),
    TrashOpened(Result<(), String>),
    Event(iced::Event),
    Scroll(f32),
    ScrollbarScrolled(f32),
    Select(usize),
    Open(usize),
    BackToGrid,
    ToggleFullscreen,
    WindowMode(Size, window::Mode),
    CellWidthChanged(f32),
    CellWidthCommitted,
    SortByChanged(scan::SortBy),
    SortDirectionToggled,
}

impl App {
    fn new(settings: settings::Settings, settings_path: Option<PathBuf>) -> (Self, Task<Message>) {
        let roots: Vec<_> = std::env::args_os().skip(1).map(PathBuf::from).collect();
        let mut app = Self {
            settings_path,
            photos: Vec::new(),
            sort_by: settings.sort_by,
            descending: settings.descending,
            loaded: HashMap::new(),
            loading: HashSet::new(),
            failed: HashSet::new(),
            selected: None,
            full_view: false,
            fullscreen: false,
            displayed_photo: None,
            roots: Vec::new(),
            scan: None,
            scan_progress: 0.0,
            scan_generation: 0,
            directory_drop: DirectoryDrop::default(),
            trash_busy: false,
            undo: Vec::new(),
            status: "Drop a directory here, or pass directories on the command line.".to_owned(),
            scroll: 0.0,
            cell_width: settings.cell_width,
            viewport: settings.window_size,
            windowed_size: settings.window_size,
            generation: 0,
        };
        let task = if roots.is_empty() {
            Task::none()
        } else {
            app.start_scan(roots)
        };
        (app, task)
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        let task = match message {
            Message::ScanProgress(generation, progress) => {
                if generation == self.scan_generation {
                    self.scan_progress = progress;
                }
                Task::none()
            }
            Message::Scanned(generation, result) => {
                if generation != self.scan_generation {
                    return Task::none();
                }
                self.scan = None;
                match result {
                    Ok(collection) => {
                        self.roots = collection.roots;
                        self.photos = collection.photos;
                        self.status = format!("{} photos", self.photos.len());
                        if collection.skipped > 0 {
                            self.status
                                .push_str(&format!(", {} entries skipped", collection.skipped));
                        }
                    }
                    Err(error) => self.status = error,
                }
                Task::none()
            }
            Message::Decoded(index, generation, result) => {
                if generation == self.generation {
                    match result {
                        Ok(photo) => {
                            let handle =
                                image::Handle::from_rgba(photo.width, photo.height, photo.pixels);
                            if self.full_view {
                                // Keep the old allocation visible and the worker slot occupied until upload finishes.
                                return image::allocate(handle).map(move |result| match result {
                                    Ok(allocation) => {
                                        Message::PhotoReady(index, generation, allocation)
                                    }
                                    Err(error) => {
                                        Message::Decoded(index, generation, Err(error.to_string()))
                                    }
                                });
                            }
                            self.failed.remove(&index);
                            self.loaded.insert(
                                index,
                                LoadedPhoto {
                                    handle,
                                    width: photo.width,
                                    height: photo.height,
                                },
                            );
                        }
                        Err(error) => {
                            if self.full_view {
                                self.displayed_photo = None;
                            }
                            self.failed.insert(index);
                            self.status = error;
                        }
                    }
                }
                self.loading.remove(&(index, generation));
                Task::none()
            }
            Message::PhotoReady(index, generation, allocation) => {
                self.loading.remove(&(index, generation));
                if generation == self.generation {
                    self.displayed_photo = Some(DisplayedPhoto {
                        generation,
                        path: self.photos[index].path.clone(),
                        allocation,
                    });
                }
                Task::none()
            }
            Message::Deleted(path, result) => {
                self.trash_busy = false;
                match result {
                    Ok(outcome) => {
                        let warning = match outcome {
                            trash_ops::DeleteOutcome::Deleted(item) => {
                                self.undo.push(item);
                                None
                            }
                            trash_ops::DeleteOutcome::DeletedWithoutUndo(warning) => Some(warning),
                        };

                        if self.scan.is_some() {
                            return self.start_scan(self.roots.clone());
                        }

                        // Remove the photo only after the operating system accepted it.
                        if let Some(index) = self.photos.iter().position(|photo| photo.path == path)
                        {
                            self.photos.remove(index);
                            self.selected = if self.photos.is_empty() {
                                None
                            } else {
                                Some(index.min(self.photos.len() - 1))
                            };
                            self.full_view = false;
                            self.reset_images();
                        }
                        self.status =
                            warning.unwrap_or_else(|| format!("{} photos", self.photos.len()));
                    }
                    Err(error) => self.status = error,
                }
                self.scroll = self.scroll.clamp(0.0, self.max_scroll());
                self.sync_scrollbar()
            }
            Message::Restored(path, photo) => {
                self.trash_busy = false;
                if self.scan.is_some() {
                    return self.start_scan(self.roots.clone());
                }
                self.status = format!("Restored {}", path.display());
                if let Some(photo) = photo {
                    if self.roots.iter().any(|root| path.starts_with(root))
                        && !self.photos.iter().any(|existing| existing.path == path)
                    {
                        self.photos.push(photo);
                        scan::sort(&mut self.photos, self.sort_by, self.descending);
                        self.selected = self.photos.iter().position(|photo| photo.path == path);
                        self.reset_images();
                    }
                } else {
                    self.status.push_str(", but could not read its metadata");
                }
                Task::none()
            }
            Message::RestoreFailed(item, error) => {
                self.trash_busy = false;
                self.undo.push(item);
                self.status = error;
                Task::none()
            }
            Message::TrashOpened(result) => {
                if let Err(error) = result {
                    self.status = error;
                }
                Task::none()
            }
            Message::Event(event) => self.handle_event(event),
            Message::Scroll(delta) => {
                self.scroll = (self.scroll + delta).clamp(0.0, self.max_scroll());
                self.sync_scrollbar()
            }
            Message::ScrollbarScrolled(scroll) => {
                self.scroll = scroll.clamp(0.0, self.max_scroll());
                Task::none()
            }
            Message::Select(index) => {
                self.selected = Some(index);
                Task::none()
            }
            Message::Open(index) => {
                self.selected = Some(index);
                self.full_view = true;
                self.reset_images();
                Task::none()
            }
            Message::BackToGrid => self.back_to_grid(),
            Message::ToggleFullscreen => self.toggle_fullscreen(),
            Message::WindowMode(size, mode) => {
                if size == self.viewport {
                    if mode == window::Mode::Windowed && size != self.windowed_size {
                        self.windowed_size = size;
                        self.save_settings();
                    }
                    self.update_fullscreen(mode == window::Mode::Fullscreen)
                } else {
                    Task::none()
                }
            }
            Message::CellWidthChanged(width) => {
                self.cell_width = width;
                self.scroll = self.scroll.clamp(0.0, self.max_scroll());
                self.sync_scrollbar()
            }
            Message::CellWidthCommitted => {
                self.save_settings();
                self.reset_images();
                Task::none()
            }
            Message::SortByChanged(sort_by) => {
                self.sort_by = sort_by;
                self.save_settings();
                self.sort_photos()
            }
            Message::SortDirectionToggled => {
                self.descending = !self.descending;
                self.save_settings();
                self.sort_photos()
            }
        };

        Task::batch([task, self.schedule_decodes()])
    }

    fn view(&self) -> Element<'_, Message> {
        if self.scan.is_some() {
            let progress = container(progress_bar(0.0..=1.0, self.scan_progress)).width(400);
            return container(progress).center_x(Fill).center_y(Fill).into();
        }
        let content = if self.full_view {
            self.full_view()
        } else {
            self.grid_view()
        };
        if self.fullscreen {
            return content;
        }

        let toolbar = if self.full_view
            && let Some(index) = self.viewed_photo_index()
        {
            row![
                text(format!("Photo {} of {}", index + 1, self.photos.len())),
                button("Back to grid")
                    .on_press(Message::BackToGrid)
                    .padding([2, 8]),
            ]
        } else {
            row![
                text(&self.status),
                slider(120.0..=1200.0, self.cell_width, Message::CellWidthChanged)
                    .step(10.0)
                    .on_release(Message::CellWidthCommitted)
                    .width(240),
                text("Sort by"),
                pick_list(
                    [
                        scan::SortBy::Filename,
                        scan::SortBy::ExifTime,
                        scan::SortBy::Created,
                        scan::SortBy::Modified,
                    ],
                    Some(self.sort_by),
                    Message::SortByChanged,
                )
                .padding([2, 8]),
                button(if self.descending {
                    "Descending"
                } else {
                    "Ascending"
                })
                .on_press(Message::SortDirectionToggled)
                .padding([2, 8]),
            ]
        }
        .push(
            button("Full screen")
                .on_press(Message::ToggleFullscreen)
                .padding([2, 8]),
        )
        .spacing(12)
        .padding(8)
        .height(42)
        .align_y(iced::Alignment::Center);
        let toolbar = container(toolbar).width(Fill).style(|_| container::Style {
            background: Some(Color::from_rgb8(64, 64, 64).into()),
            ..container::Style::default()
        });

        column![toolbar, content].into()
    }

    fn grid_view(&self) -> Element<'_, Message> {
        let grid = canvas(GridCanvas {
            photos: &self.photos,
            loaded: &self.loaded,
            selected: self.selected,
            scroll: self.scroll,
            cell_width: self.cell_width,
        })
        .width(Fill)
        .height(Fill);
        let scrollbar = scrollable(space().height(grid_height(
            self.photos.len(),
            self.grid_width(),
            self.cell_width,
        )))
        .id(iced::widget::Id::new("grid-scrollbar"))
        .width(10)
        .height(Fill)
        .on_scroll(|viewport| Message::ScrollbarScrolled(viewport.absolute_offset().y));
        row![grid, scrollbar].into()
    }

    fn full_view(&self) -> Element<'_, Message> {
        if let Some(photo) = &self.displayed_photo {
            image(photo.allocation.handle().clone())
                .content_fit(ContentFit::Contain)
                .width(Fill)
                .height(Fill)
                .into()
        } else {
            let failed = self
                .selected
                .is_some_and(|index| self.failed.contains(&index));
            container(text(if failed {
                "Could not load photo"
            } else {
                "Loading..."
            }))
            .center_x(Fill)
            .center_y(Fill)
            .into()
        }
    }

    fn subscription(&self) -> iced::Subscription<Message> {
        iced::event::listen().map(Message::Event)
    }

    fn handle_event(&mut self, event: iced::Event) -> Task<Message> {
        match event {
            iced::Event::Window(iced::window::Event::FileHovered(path)) if path.is_dir() => {
                self.directory_drop.hover(path);
                Task::none()
            }
            iced::Event::Window(iced::window::Event::FileDropped(path)) if path.is_dir() => {
                match self.directory_drop.drop(path) {
                    Some(roots) => self.start_scan(roots),
                    None => Task::none(),
                }
            }
            iced::Event::Window(iced::window::Event::FilesHoveredLeft) => {
                self.directory_drop.leave();
                Task::none()
            }
            iced::Event::Window(
                iced::window::Event::Opened { size, .. } | iced::window::Event::Resized(size),
            ) => {
                // Some platforms report zero dimensions when the window is minimized.
                if size.width <= 0.0 || size.height <= 0.0 {
                    return Task::none();
                }
                // Keep the first visible photo in view when the column count changes.
                let old_columns = columns(self.grid_width(), self.cell_width);
                self.viewport = size;
                let new_columns = columns(self.grid_width(), self.cell_width);
                if old_columns != new_columns {
                    let row_height = self.cell_width + 12.0;
                    let row = (self.scroll / row_height).floor() as usize;
                    self.scroll = (row * old_columns / new_columns) as f32 * row_height
                        + self.scroll % row_height;
                }
                self.scroll = self.scroll.clamp(0.0, self.max_scroll());
                let scroll = if self.full_view {
                    self.reset_images();
                    Task::none()
                } else {
                    self.sync_scrollbar()
                };
                let mode = window::oldest()
                    .and_then(window::mode)
                    .map(move |mode| Message::WindowMode(size, mode));
                Task::batch([scroll, mode])
            }
            iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                key,
                modifiers,
                repeat,
                ..
            }) if self.scan.is_none() => {
                if modifiers.command() && key.as_ref() == Key::Character("z") {
                    return self.undo_delete();
                }
                if modifiers.command() && modifiers.shift() && key.as_ref() == Key::Character("t") {
                    return Task::perform(
                        async {
                            tokio::task::spawn_blocking(trash_ops::open_system_trash)
                                .await
                                .map_err(|error| error.to_string())
                                .and_then(|result| result)
                        },
                        Message::TrashOpened,
                    );
                }

                #[cfg(target_os = "macos")]
                let delete =
                    modifiers.command() && key.as_ref() == Key::Named(key::Named::Backspace);
                #[cfg(not(target_os = "macos"))]
                let delete = key.as_ref() == Key::Named(key::Named::Delete);
                if delete {
                    return self.delete_selected();
                }

                match key.as_ref() {
                    Key::Character("f") if !repeat && modifiers.is_empty() => {
                        return self.toggle_fullscreen();
                    }
                    Key::Named(key::Named::Escape) if !repeat && self.full_view => {
                        return self.back_to_grid();
                    }
                    Key::Named(key::Named::Escape) if !repeat && self.fullscreen => {
                        return self.toggle_fullscreen();
                    }
                    Key::Named(key::Named::Enter) if !self.full_view => {
                        if self.selected.is_some() {
                            self.full_view = true;
                            self.reset_images();
                        }
                    }
                    Key::Named(
                        named @ (key::Named::ArrowLeft
                        | key::Named::ArrowRight
                        | key::Named::ArrowUp
                        | key::Named::ArrowDown
                        | key::Named::PageUp
                        | key::Named::PageDown
                        | key::Named::Home
                        | key::Named::End),
                    ) => {
                        let grid = !self.full_view;
                        self.navigate(named);
                        if grid {
                            return self.sync_scrollbar();
                        }
                    }
                    _ => {}
                }
                Task::none()
            }
            _ => Task::none(),
        }
    }

    fn start_scan(&mut self, roots: Vec<PathBuf>) -> Task<Message> {
        self.scan_generation = self.scan_generation.wrapping_add(1);
        self.photos.clear();
        self.selected = None;
        self.full_view = false;
        self.roots = roots.clone();
        self.scan_progress = 0.0;
        self.scroll = 0.0;
        self.reset_images();

        let generation = self.scan_generation;
        let sort_by = self.sort_by;
        let descending = self.descending;
        let (task, handle) = Task::stream(iced::stream::channel(1, async move |mut sender| {
            let mut updates = sender.clone();
            let result = tokio::task::spawn_blocking(move || {
                let mut collection = scan::collect(roots, |progress| {
                    match updates.try_send(Message::ScanProgress(generation, progress)) {
                        Ok(()) => true,
                        Err(error) => error.is_full(),
                    }
                });
                scan::sort(&mut collection.photos, sort_by, descending);
                collection
            })
            .await
            .map_err(|error| error.to_string());
            let _ = sender.send(Message::Scanned(generation, result)).await;
        }))
        .abortable();
        self.scan = Some(handle.abort_on_drop());
        task
    }

    fn delete_selected(&mut self) -> Task<Message> {
        if self.trash_busy {
            return Task::none();
        }
        // During navigation the visible photo may still be the previous selection.
        if self
            .displayed_photo
            .as_ref()
            .is_some_and(|photo| photo.generation != self.generation)
        {
            return Task::none();
        }
        let Some(path) = self
            .selected
            .and_then(|index| self.photos.get(index))
            .map(|photo| photo.path.clone())
        else {
            return Task::none();
        };

        self.trash_busy = true;
        self.status = format!("Moving {} to Trash...", path.display());
        Task::perform(
            async move {
                let delete_path = path.clone();
                let result = tokio::task::spawn_blocking(move || trash_ops::delete(&delete_path))
                    .await
                    .map_err(|error| error.to_string())
                    .and_then(|result| result);
                (path, result)
            },
            |(path, result)| Message::Deleted(path, result),
        )
    }

    fn undo_delete(&mut self) -> Task<Message> {
        if self.trash_busy {
            return Task::none();
        }
        let Some(item) = self.undo.pop() else {
            return Task::none();
        };

        self.trash_busy = true;
        let task_item = item.clone();
        Task::future(async move {
            let result = tokio::task::spawn_blocking(move || {
                let path = trash_ops::restore(&task_item)?;
                let photo = scan::read_photo(&path);
                Ok((path, photo))
            })
            .await
            .map_err(|error| error.to_string())
            .and_then(|result| result);
            match result {
                Ok((path, photo)) => Message::Restored(path, photo),
                Err(error) => Message::RestoreFailed(item, error),
            }
        })
    }

    fn update_fullscreen(&mut self, fullscreen: bool) -> Task<Message> {
        if self.fullscreen == fullscreen {
            return Task::none();
        }
        self.fullscreen = fullscreen;
        if self.full_view {
            self.reset_images();
            Task::none()
        } else {
            self.scroll = self.scroll.min(self.max_scroll());
            self.sync_scrollbar()
        }
    }

    fn toggle_fullscreen(&mut self) -> Task<Message> {
        let layout = self.update_fullscreen(!self.fullscreen);
        let mode = if self.fullscreen {
            window::Mode::Fullscreen
        } else {
            window::Mode::Windowed
        };
        Task::batch([
            layout,
            window::oldest().and_then(move |id| window::set_mode(id, mode)),
        ])
    }

    fn viewed_photo_index(&self) -> Option<usize> {
        // During navigation the previous photo stays visible until its replacement is ready.
        if let Some(displayed) = &self.displayed_photo
            && displayed.generation != self.generation
        {
            return self
                .photos
                .iter()
                .position(|photo| photo.path == displayed.path);
        }
        self.selected
    }

    fn back_to_grid(&mut self) -> Task<Message> {
        self.selected = self.viewed_photo_index();
        self.full_view = false;
        self.reset_images();

        // Preserve the offset if the selected card is visible. Otherwise center its row.
        if let Some(index) = self.selected {
            let row = index / columns(self.grid_width(), self.cell_width);
            let top = row as f32 * (self.cell_width + 12.0) + 6.0;
            let height = self.content_height();
            if top >= self.scroll + height || top + self.cell_width <= self.scroll {
                self.scroll =
                    (top + (self.cell_width - height) / 2.0).clamp(0.0, self.max_scroll());
            }
        }
        self.sync_scrollbar()
    }

    fn navigate(&mut self, named: key::Named) {
        if self.photos.is_empty() {
            return;
        }
        let columns = columns(self.grid_width(), self.cell_width);
        let visible_rows = (self.content_height() / (self.cell_width + 12.0))
            .floor()
            .max(1.0) as usize;
        let first_visible = (self.scroll / (self.cell_width + 12.0)).floor() as usize * columns;
        let current = self
            .selected
            .unwrap_or(first_visible.min(self.photos.len() - 1));
        self.selected = Some(navigation_target(
            current,
            self.photos.len(),
            columns,
            visible_rows,
            named,
        ));

        if self.full_view {
            if self.selected != Some(current) {
                self.reset_images();
            }
            return;
        }

        // Keep a keyboard-selected row inside the visible grid area.
        let selected = self.selected.unwrap();
        let top = (selected / columns) as f32 * (self.cell_width + 12.0);
        let bottom = top + self.cell_width + 12.0;
        if top < self.scroll {
            self.scroll = top;
        } else if bottom > self.scroll + self.content_height() {
            self.scroll = bottom - self.content_height();
        }
        self.scroll = self.scroll.clamp(0.0, self.max_scroll());
    }

    fn save_settings(&mut self) {
        let Some(path) = &self.settings_path else {
            return;
        };
        let settings = settings::Settings {
            cell_width: self.cell_width,
            sort_by: self.sort_by,
            descending: self.descending,
            window_size: self.windowed_size,
        };
        if let Err(error) = settings.save(path) {
            self.status = format!("Could not save settings: {error}");
            eprintln!("Could not save settings to {}: {error}", path.display());
        }
    }

    fn sort_photos(&mut self) -> Task<Message> {
        // Preserve selection by path and invalidate thumbnails indexed by the old order.
        let selected = self.selected.map(|index| self.photos[index].path.clone());
        scan::sort(&mut self.photos, self.sort_by, self.descending);
        self.selected =
            selected.and_then(|path| self.photos.iter().position(|photo| photo.path == path));
        self.scroll = 0.0;
        self.reset_images();
        self.sync_scrollbar()
    }

    fn reset_images(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.loaded.clear();
        self.failed.clear();
        if !self.full_view {
            self.displayed_photo = None;
        }
    }

    fn schedule_decodes(&mut self) -> Task<Message> {
        if self.scan.is_some() || self.photos.is_empty() {
            return Task::none();
        }

        let (range, target_width, target_height) = if self.full_view {
            if self
                .displayed_photo
                .as_ref()
                .is_some_and(|photo| photo.generation == self.generation)
            {
                return Task::none();
            }
            let Some(index) = self.selected else {
                return Task::none();
            };
            (
                index..index + 1,
                self.viewport.width.max(1.0) as u32,
                self.content_height() as u32,
            )
        } else {
            (
                resident_range(
                    self.photos.len(),
                    self.grid_width(),
                    self.content_height(),
                    self.scroll,
                    self.cell_width,
                ),
                (self.cell_width - 16.0).max(1.0) as u32,
                (self.cell_width - 30.0).max(1.0) as u32,
            )
        };

        // Keep only the viewport and a small scroll margin resident.
        self.loaded.retain(|index, _| range.contains(index));
        self.failed.retain(|index| range.contains(index));
        let available = 4usize.saturating_sub(self.loading.len());
        let generation = self.generation;
        let mut tasks = Vec::new();
        for index in range {
            if tasks.len() == available {
                break;
            }
            if self.loaded.contains_key(&index)
                || self.loading.contains(&(index, generation))
                || self.failed.contains(&index)
            {
                continue;
            }

            let photo = self.photos[index].clone();
            self.loading.insert((index, generation));
            tasks.push(Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || {
                        decode::decode(&photo.path, photo.orientation, target_width, target_height)
                    })
                    .await
                    .map_err(|error| error.to_string())
                    .and_then(|result| result)
                },
                move |result| Message::Decoded(index, generation, result),
            ));
        }
        Task::batch(tasks)
    }

    fn grid_width(&self) -> f32 {
        (self.viewport.width - 10.0).max(1.0)
    }

    fn content_height(&self) -> f32 {
        if self.fullscreen {
            self.viewport.height
        } else {
            (self.viewport.height - 42.0).max(1.0)
        }
    }

    fn max_scroll(&self) -> f32 {
        (grid_height(self.photos.len(), self.grid_width(), self.cell_width) - self.content_height())
            .max(0.0)
    }

    fn sync_scrollbar(&self) -> Task<Message> {
        iced::widget::operation::scroll_to(
            iced::widget::Id::new("grid-scrollbar"),
            iced::widget::operation::AbsoluteOffset {
                x: 0.0,
                y: self.scroll,
            },
        )
    }
}

fn columns(viewport_width: f32, cell_width: f32) -> usize {
    ((viewport_width + 12.0) / (cell_width + 12.0))
        .floor()
        .max(1.0) as usize
}

fn grid_left(viewport_width: f32, cell_width: f32) -> f32 {
    let width = columns(viewport_width, cell_width) as f32 * (cell_width + 12.0);
    ((viewport_width - width) / 2.0).max(0.0)
}

fn grid_height(count: usize, viewport_width: f32, cell_width: f32) -> f32 {
    let rows = count.div_ceil(columns(viewport_width, cell_width));
    rows as f32 * (cell_width + 12.0)
}

fn resident_range(
    count: usize,
    viewport_width: f32,
    viewport_height: f32,
    scroll: f32,
    cell_width: f32,
) -> std::ops::Range<usize> {
    let columns = columns(viewport_width, cell_width);
    let row_height = cell_width + 12.0;
    let first_row = (scroll / row_height).floor().max(0.0) as usize;
    let last_row = ((scroll + viewport_height) / row_height).ceil() as usize;
    let first = first_row.saturating_sub(2) * columns;
    let end = ((last_row + 2) * columns).min(count);
    first.min(end)..end
}

fn navigation_target(
    current: usize,
    count: usize,
    columns: usize,
    visible_rows: usize,
    named: key::Named,
) -> usize {
    let page = columns * visible_rows;
    match named {
        key::Named::ArrowLeft => current.saturating_sub(1),
        key::Named::ArrowRight => (current + 1).min(count - 1),
        key::Named::ArrowUp => current.saturating_sub(columns),
        key::Named::ArrowDown => (current + columns).min(count - 1),
        key::Named::PageUp => current.saturating_sub(page),
        key::Named::PageDown => (current + page).min(count - 1),
        key::Named::Home => 0,
        key::Named::End => count - 1,
        _ => current,
    }
}

struct GridCanvas<'a> {
    photos: &'a [scan::Photo],
    loaded: &'a HashMap<usize, LoadedPhoto>,
    selected: Option<usize>,
    scroll: f32,
    cell_width: f32,
}

#[derive(Default)]
struct GridState {
    last_click: Option<(usize, Instant)>,
}

impl canvas::Program<Message> for GridCanvas<'_> {
    type State = GridState;

    fn update(
        &self,
        state: &mut Self::State,
        event: &canvas::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        if let canvas::Event::Mouse(mouse::Event::WheelScrolled { delta }) = event {
            let amount = match delta {
                mouse::ScrollDelta::Lines { y, .. } => -y * 70.0,
                mouse::ScrollDelta::Pixels { y, .. } => -y,
            };
            return Some(canvas::Action::publish(Message::Scroll(amount)).and_capture());
        }

        if let canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) = event {
            let position = cursor.position_in(bounds)?;
            let columns = columns(bounds.width, self.cell_width);
            let left = grid_left(bounds.width, self.cell_width);
            if position.x < left {
                return None;
            }
            let x = position.x - left;
            let y = position.y + self.scroll;
            let column = (x / (self.cell_width + 12.0)).floor() as usize;
            let row = (y / (self.cell_width + 12.0)).floor() as usize;
            let card_x = x - column as f32 * (self.cell_width + 12.0);
            let card_y = y - row as f32 * (self.cell_width + 12.0);
            if column >= columns
                || card_x < 6.0
                || card_x > self.cell_width + 6.0
                || card_y < 6.0
                || card_y > self.cell_width + 6.0
            {
                return None;
            }
            let index = row * columns + column;
            if index >= self.photos.len() {
                return None;
            }

            let now = Instant::now();
            let double_click = state.last_click.is_some_and(|(previous, at)| {
                previous == index && now - at < Duration::from_millis(400)
            });
            state.last_click = Some((index, now));
            let message = if double_click {
                Message::Open(index)
            } else {
                Message::Select(index)
            };
            return Some(canvas::Action::publish(message).and_capture());
        }
        None
    }

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &iced::Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut frame = canvas::Frame::new(renderer, bounds.size());
        frame.fill_rectangle(Point::ORIGIN, bounds.size(), Color::from_rgb8(44, 43, 43));

        let range = resident_range(
            self.photos.len(),
            bounds.width,
            bounds.height,
            self.scroll,
            self.cell_width,
        );
        let columns = columns(bounds.width, self.cell_width);
        let left = grid_left(bounds.width, self.cell_width);
        for index in range {
            let row = index / columns;
            let column = index % columns;
            let x = left + column as f32 * (self.cell_width + 12.0) + 6.0;
            let y = row as f32 * (self.cell_width + 12.0) - self.scroll + 6.0;
            let selected = self.selected == Some(index);
            frame.fill_rectangle(
                Point::new(x, y),
                Size::new(self.cell_width, self.cell_width),
                if selected {
                    Color::from_rgb8(183, 178, 151)
                } else {
                    Color::from_rgb8(232, 232, 232)
                },
            );

            let image_bounds = Rectangle::new(
                Point::new(x + 8.0, y + 22.0),
                Size::new(self.cell_width - 16.0, self.cell_width - 30.0),
            );

            if let Some(photo) = self.loaded.get(&index) {
                let (width, height) = decode::fit_size(
                    photo.width,
                    photo.height,
                    image_bounds.width as u32,
                    image_bounds.height as u32,
                );
                let fitted = Rectangle::new(
                    Point::new(
                        image_bounds.x + (image_bounds.width - width as f32) / 2.0,
                        image_bounds.y + (image_bounds.height - height as f32) / 2.0,
                    ),
                    Size::new(width as f32, height as f32),
                );
                frame.draw_image(fitted, canvas::Image::new(photo.handle.clone()));
            }

            frame.fill_text(canvas::Text {
                content: self.photos[index]
                    .path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                position: Point::new(x + 3.0, y + 2.0),
                color: if selected {
                    Color::from_rgb8(44, 43, 43)
                } else {
                    Color::from_rgb8(92, 92, 92)
                },
                size: iced::Pixels(9.0),
                max_width: self.cell_width - 6.0,
                ..canvas::Text::default()
            });
        }
        vec![frame.into_geometry()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn returning_to_grid_preserves_the_offset_or_reveals_the_viewed_photo() {
        //
        // Arrange
        //
        let (mut app, _) = App::new(settings::Settings::default(), None);
        app.scan = None;
        app.viewport = Size::new(800.0, 600.0);
        app.cell_width = 200.0;
        let file = tempfile::NamedTempFile::new().unwrap();
        app.photos = vec![scan::read_photo(file.path()).unwrap(); 90];
        let _ = app.update(Message::ScrollbarScrolled(280.0));

        //
        // Act
        //
        let _ = app.update(Message::Open(5));
        let _ = app.update(Message::BackToGrid);
        assert_eq!(app.selected, Some(5));
        assert_eq!(app.scroll, 280.0);
        let _ = app.update(Message::Open(5));
        app.navigate(key::Named::PageDown);
        app.navigate(key::Named::PageDown);
        let _ = app.update(Message::BackToGrid);

        //
        // Assert
        //
        assert_eq!(app.selected, Some(17));
        assert_eq!(app.scroll, 887.0);
    }

    #[test]
    fn full_view_keeps_the_visible_photo_until_the_latest_selection_loads() {
        use iced_tiny_skia::core::image::Renderer as _;

        //
        // Arrange
        //
        let (mut app, _) = App::new(settings::Settings::default(), None);
        app.scan = None;
        let file = tempfile::NamedTempFile::new().unwrap();
        app.photos = vec![scan::read_photo(file.path()).unwrap(); 3];
        app.photos[2].path = PathBuf::from("third.jpg");
        let pixels = decode::DecodedPhoto {
            pixels: vec![0, 0, 0, 255],
            width: 1,
            height: 1,
        };
        let renderer = iced_tiny_skia::Renderer::new(iced::Font::default(), iced::Pixels(16.0));
        let allocate = || {
            renderer
                .load_image(&image::Handle::from_rgba(1, 1, pixels.pixels.clone()))
                .unwrap()
        };
        let _ = app.update(Message::Open(0));
        let _ = app.update(Message::Decoded(0, app.generation, Ok(pixels.clone())));
        let _ = app.update(Message::PhotoReady(0, app.generation, allocate()));
        let first = app.displayed_photo.clone();

        //
        // Act
        //
        app.navigate(key::Named::ArrowRight);
        let skipped = app.generation;
        let _ = app.update(Message::Decoded(1, skipped, Ok(pixels.clone())));
        app.navigate(key::Named::ArrowRight);
        let _ = app.update(Message::PhotoReady(1, skipped, allocate()));
        let _ = app.update(Message::Decoded(2, app.generation, Ok(pixels.clone())));
        assert_eq!(app.displayed_photo, first);
        assert_eq!(app.viewed_photo_index(), Some(0));
        let _ = app.delete_selected();
        assert!(!app.trash_busy);
        let latest = allocate();
        let _ = app.update(Message::PhotoReady(2, app.generation, latest.clone()));

        //
        // Assert
        //
        assert_eq!(app.displayed_photo.as_ref().unwrap().allocation, latest);
        assert_eq!(app.viewed_photo_index(), Some(2));
        app.navigate(key::Named::ArrowLeft);
        let _ = app.update(Message::BackToGrid);
        assert_eq!(app.selected, Some(2));
        assert!(app.displayed_photo.is_none());
    }

    #[test]
    fn a_cache_reset_keeps_old_decodes_in_the_worker_limit() {
        //
        // Arrange
        //
        let (mut app, _) = App::new(settings::Settings::default(), None);
        app.scan = None;
        let file = tempfile::NamedTempFile::new().unwrap();
        app.photos = vec![scan::read_photo(file.path()).unwrap(); 8];
        let old = app.generation;
        let _ = app.update(Message::Scroll(0.0));
        assert_eq!(app.loading.len(), 4);

        //
        // Act
        //
        let _ = app.update(Message::Open(0));
        let before_completion = app.loading.clone();
        let _ = app.update(Message::Decoded(0, old, Err("stale".to_owned())));

        //
        // Assert
        //
        assert!(
            before_completion
                .iter()
                .all(|(_, generation)| *generation == old)
        );
        assert_eq!(before_completion.len(), 4);
        assert_eq!(app.loading.len(), 4);
        assert!(app.loading.contains(&(0, app.generation)));
        assert!(!app.failed.contains(&0));
    }

    #[test]
    fn undo_updates_only_the_active_collection_and_inserts_a_photo_once() {
        //
        // Arrange
        //
        let (mut app, _) = App::new(settings::Settings::default(), None);
        app.scan = None;
        let album = tempfile::tempdir().unwrap();
        let file = tempfile::NamedTempFile::new_in(&album).unwrap();
        let path = file.path().canonicalize().unwrap();
        let restored = Message::Restored(path.clone(), scan::read_photo(&path));
        app.roots = vec![album.path().join("other")];

        //
        // Act
        //
        let _ = app.update(restored.clone());
        assert!(app.photos.is_empty());
        app.roots = vec![album.path().canonicalize().unwrap()];
        let _ = app.update(restored.clone());
        let _ = app.update(restored);

        //
        // Assert
        //
        assert_eq!(app.photos.len(), 1);
        assert_eq!(app.photos[0].path, path);
    }

    #[test]
    fn settings_survive_ui_changes_and_restart() {
        //
        // Arrange
        //
        let directory =
            std::env::temp_dir().join(format!("oakphotos-app-settings-{}", std::process::id()));
        let path = directory.join("settings.conf");
        let (mut app, _) = App::new(settings::Settings::default(), Some(path.clone()));

        //
        // Act
        //
        let _ = app.update(Message::CellWidthChanged(420.0));
        let _ = app.update(Message::CellWidthCommitted);
        let thumbnail_size = settings::Settings::load(&path).unwrap().cell_width;
        let _ = app.update(Message::SortByChanged(scan::SortBy::Created));
        let sort_by = settings::Settings::load(&path).unwrap().sort_by;
        let _ = app.update(Message::SortDirectionToggled);
        let descending = settings::Settings::load(&path).unwrap().descending;
        let _ = app.update(Message::Event(iced::Event::Window(
            iced::window::Event::Resized(Size::new(1280.0, 720.0)),
        )));
        let _ = app.update(Message::WindowMode(
            Size::new(1280.0, 720.0),
            window::Mode::Windowed,
        ));
        let fullscreen_size = Size::new(1920.0, 1080.0);
        let _ = app.update(Message::Event(iced::Event::Window(window::Event::Resized(
            fullscreen_size,
        ))));
        let _ = app.update(Message::WindowMode(
            fullscreen_size,
            window::Mode::Fullscreen,
        ));
        let _ = app.update(Message::CellWidthCommitted);
        let _ = app.update(Message::Event(iced::Event::Window(
            iced::window::Event::Resized(Size::ZERO),
        )));
        let settings = settings::Settings::load(&path).unwrap();
        let (restored, _) = App::new(settings, None);
        std::fs::remove_dir_all(directory).unwrap();

        //
        // Assert
        //
        assert_eq!(thumbnail_size, 420.0);
        assert_eq!(sort_by, scan::SortBy::Created);
        assert!(!descending);
        assert_eq!(restored.cell_width, 420.0);
        assert_eq!(restored.sort_by, scan::SortBy::Created);
        assert!(!restored.descending);
        assert_eq!(restored.viewport, Size::new(1280.0, 720.0));
    }

    #[test]
    fn changing_sort_preserves_selection_and_rejects_old_thumbnails() {
        //
        // Arrange
        //
        let (mut app, _) = App::new(settings::Settings::default(), None);
        app.scan = None;
        app.descending = false;
        let photo = scan::Photo {
            path: PathBuf::from("b.jpg"),
            timestamp: 0,
            created: std::time::UNIX_EPOCH,
            modified: std::time::UNIX_EPOCH,
            orientation: 1,
        };
        app.photos = vec![
            photo.clone(),
            scan::Photo {
                path: PathBuf::from("a.jpg"),
                ..photo
            },
        ];
        app.selected = Some(0);
        app.scroll = 100.0;
        let generation = app.generation;
        app.loaded.insert(
            0,
            LoadedPhoto {
                handle: image::Handle::from_rgba(1, 1, vec![0, 0, 0, 255]),
                width: 1,
                height: 1,
            },
        );

        //
        // Act
        //
        let _ = app.update(Message::SortByChanged(scan::SortBy::Filename));
        let _ = app.update(Message::Decoded(
            0,
            generation,
            Ok(decode::DecodedPhoto {
                pixels: vec![0, 0, 0, 255],
                width: 1,
                height: 1,
            }),
        ));

        //
        // Assert
        //
        assert_eq!(app.photos[0].path, PathBuf::from("a.jpg"));
        assert_eq!(app.photos[1].path, PathBuf::from("b.jpg"));
        assert_eq!(app.selected, Some(1));
        assert_eq!(app.scroll, 0.0);
        assert!(app.loaded.is_empty());
        assert_eq!(app.generation, generation + 1);

        // The direction control keeps the same photo selected when reversing order.
        let _ = app.update(Message::SortDirectionToggled);
        assert!(app.descending);
        assert_eq!(app.photos[0].path, PathBuf::from("b.jpg"));
        assert_eq!(app.photos[1].path, PathBuf::from("a.jpg"));
        assert_eq!(app.selected, Some(0));
    }

    #[test]
    fn resident_range_is_bounded_around_the_viewport() {
        //
        // Arrange
        //
        let count = 10_000;

        //
        // Act
        //
        let range = resident_range(count, 1200.0, 800.0, 20_000.0, 280.0);

        //
        // Assert
        //
        assert!(range.start > 0);
        assert!(range.end < count);
        assert!(range.len() < 100);
    }

    #[test]
    fn page_down_moves_by_one_visible_page() {
        //
        // Arrange
        //
        let current = 5;

        //
        // Act
        //
        let target = navigation_target(current, 100, 4, 3, key::Named::PageDown);

        //
        // Assert
        //
        assert_eq!(target, 17);
    }

    #[test]
    fn directories_from_one_drop_are_started_as_one_batch() {
        //
        // Arrange
        //
        let mut drop = DirectoryDrop::default();
        drop.hover(PathBuf::from("first"));
        drop.hover(PathBuf::from("second"));

        //
        // Act
        //
        let roots = drop.drop(PathBuf::from("first"));
        let duplicate_event = drop.drop(PathBuf::from("second"));

        //
        // Assert
        //
        assert_eq!(
            roots,
            Some(vec![PathBuf::from("first"), PathBuf::from("second")])
        );
        assert_eq!(duplicate_event, None);
    }
}
