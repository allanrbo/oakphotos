mod decode;
mod scan;

use iced::keyboard::{Key, key};
use iced::mouse;
use iced::widget::{button, canvas, column, container, image, row, slider, text};
use iced::{Color, ContentFit, Element, Fill, Point, Rectangle, Size, Task, Theme};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn main() -> iced::Result {
    iced::application(App::new, App::update, App::view)
        .title("Photo viewer")
        .subscription(App::subscription)
        .run()
}

#[derive(Debug)]
struct App {
    photos: Vec<scan::Photo>,
    loaded: HashMap<usize, LoadedPhoto>,
    loading: HashMap<usize, u64>,
    failed: HashSet<usize>,
    selected: Option<usize>,
    full_view: bool,
    scanning: bool,
    deleting: bool,
    status: String,
    scroll: f32,
    cell_width: f32,
    viewport: Size,
    generation: u64,
}

#[derive(Debug, Clone)]
struct LoadedPhoto {
    handle: iced::widget::image::Handle,
    width: u32,
    height: u32,
}

#[derive(Debug, Clone)]
enum Message {
    Scanned(Result<Vec<scan::Photo>, String>),
    Decoded(usize, u64, Result<decode::DecodedPhoto, String>),
    Deleted(PathBuf, Result<(), String>),
    Event(iced::Event),
    Scroll(f32),
    Select(usize),
    Open(usize),
    BackToGrid,
    DeleteSelected,
    CellWidthChanged(f32),
    CellWidthCommitted,
}

impl App {
    fn new() -> (Self, Task<Message>) {
        let roots: Vec<_> = std::env::args_os().skip(1).map(PathBuf::from).collect();
        let scanning = !roots.is_empty();
        let status = if scanning {
            "Scanning metadata...".to_owned()
        } else {
            "Drop a directory here, or pass directories on the command line.".to_owned()
        };
        let app = Self {
            photos: Vec::new(),
            loaded: HashMap::new(),
            loading: HashMap::new(),
            failed: HashSet::new(),
            selected: None,
            full_view: false,
            scanning,
            deleting: false,
            status,
            scroll: 0.0,
            cell_width: 280.0,
            viewport: Size::new(1200.0, 800.0),
            generation: 0,
        };
        let task = if scanning {
            scan_task(roots)
        } else {
            Task::none()
        };
        (app, task)
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        let task = match message {
            Message::Scanned(result) => {
                self.scanning = false;
                match result {
                    Ok(photos) => {
                        self.photos = photos;
                        self.status = format!("{} photos", self.photos.len());
                    }
                    Err(error) => self.status = error,
                }
                Task::none()
            }
            Message::Decoded(index, generation, result) => {
                if self.loading.get(&index) == Some(&generation) {
                    self.loading.remove(&index);
                }
                if generation == self.generation {
                    match result {
                        Ok(photo) => {
                            self.failed.remove(&index);
                            self.loaded.insert(
                                index,
                                LoadedPhoto {
                                    handle: iced::widget::image::Handle::from_rgba(
                                        photo.width,
                                        photo.height,
                                        photo.pixels,
                                    ),
                                    width: photo.width,
                                    height: photo.height,
                                },
                            );
                        }
                        Err(error) => {
                            self.failed.insert(index);
                            self.status = error;
                        }
                    }
                }
                Task::none()
            }
            Message::Deleted(path, result) => {
                self.deleting = false;
                match result {
                    Ok(()) => {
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
                            self.status = format!("{} photos", self.photos.len());
                        }
                    }
                    Err(error) => self.status = error,
                }
                Task::none()
            }
            Message::Event(event) => self.handle_event(event),
            Message::Scroll(delta) => {
                self.scroll = (self.scroll + delta).clamp(0.0, self.max_scroll());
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
            Message::BackToGrid => {
                self.full_view = false;
                self.reset_images();
                Task::none()
            }
            Message::DeleteSelected => self.delete_selected(),
            Message::CellWidthChanged(width) => {
                self.cell_width = width;
                self.scroll = self.scroll.clamp(0.0, self.max_scroll());
                Task::none()
            }
            Message::CellWidthCommitted => {
                self.reset_images();
                Task::none()
            }
        };

        Task::batch([task, self.schedule_decodes()])
    }

    fn view(&self) -> Element<'_, Message> {
        if self.full_view {
            return self.full_view();
        }

        let delete = button("Trash").on_press_maybe(
            self.selected
                .filter(|_| !self.deleting)
                .map(|_| Message::DeleteSelected),
        );
        let toolbar = row![
            text(&self.status),
            slider(120.0..=1200.0, self.cell_width, Message::CellWidthChanged)
                .step(10.0)
                .on_release(Message::CellWidthCommitted),
            delete,
        ]
        .spacing(12)
        .padding(10)
        .align_y(iced::Alignment::Center);

        let grid = canvas(GridCanvas {
            photos: &self.photos,
            loaded: &self.loaded,
            selected: self.selected,
            scroll: self.scroll,
            cell_width: self.cell_width,
        })
        .width(Fill)
        .height(Fill);
        column![toolbar, grid].into()
    }

    fn full_view(&self) -> Element<'_, Message> {
        let toolbar = row![
            button("Grid").on_press(Message::BackToGrid),
            button("Trash").on_press_maybe(
                self.selected
                    .filter(|_| !self.deleting)
                    .map(|_| Message::DeleteSelected)
            ),
            text(&self.status),
        ]
        .spacing(12)
        .padding(10)
        .align_y(iced::Alignment::Center);

        let content: Element<'_, Message> =
            if let Some(photo) = self.selected.and_then(|index| self.loaded.get(&index)) {
                image(photo.handle.clone())
                    .content_fit(ContentFit::Contain)
                    .width(Fill)
                    .height(Fill)
                    .into()
            } else {
                container(text("Loading..."))
                    .center_x(Fill)
                    .center_y(Fill)
                    .into()
            };
        column![toolbar, content].into()
    }

    fn subscription(&self) -> iced::Subscription<Message> {
        iced::event::listen().map(Message::Event)
    }

    fn handle_event(&mut self, event: iced::Event) -> Task<Message> {
        match event {
            iced::Event::Window(iced::window::Event::FileDropped(path)) if path.is_dir() => {
                self.photos.clear();
                self.selected = None;
                self.full_view = false;
                self.scanning = true;
                self.status = "Scanning metadata...".to_owned();
                self.reset_images();
                scan_task(vec![path])
            }
            iced::Event::Window(
                iced::window::Event::Opened { size, .. } | iced::window::Event::Resized(size),
            ) => {
                self.viewport = size;
                if self.full_view {
                    self.reset_images();
                }
                Task::none()
            }
            iced::Event::Keyboard(iced::keyboard::Event::KeyPressed { key, .. }) => {
                match key.as_ref() {
                    Key::Named(key::Named::Escape) if self.full_view => {
                        self.full_view = false;
                        self.reset_images();
                    }
                    Key::Named(key::Named::Enter) if !self.full_view => {
                        if self.selected.is_some() {
                            self.full_view = true;
                            self.reset_images();
                        }
                    }
                    Key::Named(key::Named::Delete | key::Named::Backspace) => {
                        return self.delete_selected();
                    }
                    _ => {}
                }
                Task::none()
            }
            _ => Task::none(),
        }
    }

    fn delete_selected(&mut self) -> Task<Message> {
        if self.deleting {
            return Task::none();
        }
        let Some(path) = self
            .selected
            .and_then(|index| self.photos.get(index))
            .map(|photo| photo.path.clone())
        else {
            return Task::none();
        };

        self.deleting = true;
        self.status = format!("Moving {} to Trash...", path.display());
        Task::perform(
            async move {
                let delete_path = path.clone();
                let result = tokio::task::spawn_blocking(move || trash::delete(delete_path))
                    .await
                    .map_err(|error| error.to_string())
                    .and_then(|result| result.map_err(|error| error.to_string()));
                (path, result)
            },
            |(path, result)| Message::Deleted(path, result),
        )
    }

    fn reset_images(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.loaded.clear();
        self.loading.clear();
        self.failed.clear();
    }

    fn schedule_decodes(&mut self) -> Task<Message> {
        if self.scanning || self.photos.is_empty() {
            return Task::none();
        }

        let (range, target_width, target_height) = if self.full_view {
            let Some(index) = self.selected else {
                return Task::none();
            };
            (
                index..index + 1,
                self.viewport.width.max(1.0) as u32,
                (self.viewport.height - 60.0).max(1.0) as u32,
            )
        } else {
            (
                resident_range(
                    self.photos.len(),
                    self.viewport.width,
                    self.viewport.height - 60.0,
                    self.scroll,
                    self.cell_width,
                ),
                (self.cell_width - 12.0).max(1.0) as u32,
                (self.cell_width - 36.0).max(1.0) as u32,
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
                || self.loading.contains_key(&index)
                || self.failed.contains(&index)
            {
                continue;
            }

            let photo = self.photos[index].clone();
            self.loading.insert(index, generation);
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

    fn max_scroll(&self) -> f32 {
        (grid_height(self.photos.len(), self.viewport.width, self.cell_width)
            - (self.viewport.height - 60.0).max(0.0))
        .max(0.0)
    }
}

fn scan_task(roots: Vec<PathBuf>) -> Task<Message> {
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || scan::scan(roots))
                .await
                .map_err(|error| error.to_string())
                .and_then(|result| result)
        },
        Message::Scanned,
    )
}

fn columns(viewport_width: f32, cell_width: f32) -> usize {
    ((viewport_width + 12.0) / (cell_width + 12.0))
        .floor()
        .max(1.0) as usize
}

fn grid_height(count: usize, viewport_width: f32, cell_width: f32) -> f32 {
    let rows = count.div_ceil(columns(viewport_width, cell_width));
    rows as f32 * (cell_width + 32.0)
}

fn resident_range(
    count: usize,
    viewport_width: f32,
    viewport_height: f32,
    scroll: f32,
    cell_width: f32,
) -> std::ops::Range<usize> {
    let columns = columns(viewport_width, cell_width);
    let row_height = cell_width + 32.0;
    let first_row = (scroll / row_height).floor().max(0.0) as usize;
    let last_row = ((scroll + viewport_height) / row_height).ceil() as usize;
    let first = first_row.saturating_sub(2) * columns;
    let end = ((last_row + 2) * columns).min(count);
    first.min(end)..end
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
            let column = (position.x / (self.cell_width + 12.0)).floor() as usize;
            let row = ((position.y + self.scroll) / (self.cell_width + 32.0)).floor() as usize;
            if column >= columns {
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
        frame.fill_rectangle(Point::ORIGIN, bounds.size(), Color::from_rgb8(22, 22, 22));

        let range = resident_range(
            self.photos.len(),
            bounds.width,
            bounds.height,
            self.scroll,
            self.cell_width,
        );
        let columns = columns(bounds.width, self.cell_width);
        for index in range {
            let row = index / columns;
            let column = index % columns;
            let x = column as f32 * (self.cell_width + 12.0);
            let y = row as f32 * (self.cell_width + 32.0) - self.scroll;
            let image_bounds = Rectangle::new(
                Point::new(x + 6.0, y + 6.0),
                Size::new(self.cell_width - 12.0, self.cell_width - 36.0),
            );
            frame.fill_rectangle(
                image_bounds.position(),
                image_bounds.size(),
                Color::from_rgb8(42, 42, 42),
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

            if self.selected == Some(index) {
                frame.stroke_rectangle(
                    Point::new(x + 2.0, y + 2.0),
                    Size::new(self.cell_width - 4.0, self.cell_width - 4.0),
                    canvas::Stroke::default()
                        .with_color(Color::from_rgb8(80, 160, 255))
                        .with_width(3.0),
                );
            }
            frame.fill_text(canvas::Text {
                content: self.photos[index]
                    .path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                position: Point::new(x + 6.0, y + self.cell_width - 23.0),
                color: Color::WHITE,
                size: iced::Pixels(14.0),
                max_width: self.cell_width - 12.0,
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
}
