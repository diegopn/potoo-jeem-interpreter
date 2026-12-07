use super::*;

impl<H: Host> Interpreter<H> {
    pub(super) fn drawing_command(
        &mut self,
        geometry: &DrawGeometry,
        at: Span,
        declarations: &HashMap<String, (Type, Span)>,
        variables: &mut HashMap<String, VariableCell>,
        constants: &HashMap<String, Value>,
        routines: &HashMap<String, Routine>,
        executed_steps: &mut u64,
        control: &mut ControlFlow,
    ) -> Result<DrawingCommand, RuntimeError> {
        macro_rules! number {
            ($expression:expr) => {{
                let value = self.eval(
                    $expression,
                    declarations,
                    variables,
                    constants,
                    routines,
                    executed_steps,
                    control,
                )?;
                numeric_to_f64(&value)
                    .ok_or_else(|| runtime_error(at, "drawing values must be numeric"))?
            }};
        }
        macro_rules! point {
            ($coordinates:expr) => {{
                let (x, y) = $coordinates;
                Point {
                    x: number!(x),
                    y: number!(y),
                }
            }};
        }
        macro_rules! color {
            ($channels:expr) => {{
                let [red, green, blue] = $channels;
                checked_rgb(number!(red), number!(green), number!(blue), at)?
            }};
        }

        Ok(match geometry {
            DrawGeometry::Point(x, y) => DrawingCommand::Point(Point {
                x: number!(x),
                y: number!(y),
            }),
            DrawGeometry::Line(points) => {
                let mut values = Vec::with_capacity(points.len());
                for coordinates in points {
                    values.push(point!(coordinates));
                }
                DrawingCommand::Line(values)
            }
            DrawGeometry::Circle { center, diameter } => DrawingCommand::Circle {
                center: point!(center),
                diameter: number!(diameter),
            },
            DrawGeometry::Ellipse { center, diameters } => DrawingCommand::Ellipse {
                center: point!(center),
                diameters: point!(diameters),
            },
            DrawGeometry::Rectangle { from, to } => DrawingCommand::Rectangle {
                from: point!(from),
                to: point!(to),
            },
            DrawGeometry::Triangle(points) => {
                let mut values = points.iter();
                DrawingCommand::Triangle([
                    point!(values.next().expect("triangle has three source vertices")),
                    point!(values.next().expect("triangle has three source vertices")),
                    point!(values.next().expect("triangle has three source vertices")),
                ])
            }
            DrawGeometry::StrokeColor(channels) => DrawingCommand::SetStrokeColor(color!(channels)),
            DrawGeometry::FillColor(channels) => DrawingCommand::SetFillColor(color!(channels)),
            DrawGeometry::FillCircle { center, diameter } => DrawingCommand::FillCircle {
                center: point!(center),
                diameter: number!(diameter),
            },
            DrawGeometry::FillEllipse { center, diameters } => DrawingCommand::FillEllipse {
                center: point!(center),
                diameters: point!(diameters),
            },
            DrawGeometry::FillRectangle { from, to } => DrawingCommand::FillRectangle {
                from: point!(from),
                to: point!(to),
            },
            DrawGeometry::FillTriangle(points) => {
                let mut values = points.iter();
                DrawingCommand::FillTriangle([
                    point!(values.next().expect("triangle has three source vertices")),
                    point!(values.next().expect("triangle has three source vertices")),
                    point!(values.next().expect("triangle has three source vertices")),
                ])
            }
            DrawGeometry::FillCanvas(channels) => DrawingCommand::FillCanvas(match channels {
                Some(channels) => Some(color!(channels)),
                None => None,
            }),
            DrawGeometry::Label { position, values } => {
                let position = match position {
                    Some(coordinates) => Some(point!(coordinates)),
                    None => None,
                };
                let mut text_values = Vec::with_capacity(values.len());
                for value in values {
                    match value {
                        OutputPart::Expression(expression) => text_values.push(
                            self.eval(
                                expression,
                                declarations,
                                variables,
                                constants,
                                routines,
                                executed_steps,
                                control,
                            )?
                            .to_string(),
                        ),
                        OutputPart::Text(text) => text_values.push(text.clone()),
                        OutputPart::Newline => {
                            return Err(runtime_error(at, "newline is not a drawing-label value"));
                        }
                    }
                }
                DrawingCommand::Label {
                    position,
                    values: text_values,
                }
            }
        })
    }
}
