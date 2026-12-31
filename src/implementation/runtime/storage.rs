use super::*;

impl<H: Host> Interpreter<H> {
    pub(super) fn lvalue_cell(
        &mut self,
        target: &LValue,
        declarations: &HashMap<String, (Type, Span)>,
        variables: &mut HashMap<String, VariableCell>,
        constants: &HashMap<String, Value>,
        routines: &HashMap<String, Routine>,
        executed_steps: &mut u64,
        control: &mut ControlFlow,
    ) -> Result<VariableCell, RuntimeError> {
        match target {
            LValue::Variable { name, span } => {
                if !declarations.contains_key(name) {
                    return Err(runtime_error(*span, format!("undeclared variable {name}")));
                }
                if let Some(cell) = variables.get(name) {
                    return Ok(Rc::clone(cell));
                }
                let cell = Rc::new(RefCell::new(None));
                variables.insert(name.clone(), Rc::clone(&cell));
                Ok(cell)
            }
            LValue::Index {
                name,
                indexes,
                span,
            } => {
                if constants.contains_key(name) {
                    return Err(runtime_error(*span, "constant array cannot be changed"));
                }
                let mut values = Vec::with_capacity(indexes.len());
                for index in indexes {
                    match self.eval(
                        index,
                        declarations,
                        variables,
                        constants,
                        routines,
                        executed_steps,
                        control,
                    )? {
                        Value::Integer(value) => values.push(value),
                        _ => return Err(runtime_error(*span, "array index must be an integer")),
                    }
                }
                array_element_cell(
                    name,
                    &values,
                    &self.active_arrays,
                    &self.active_records,
                    variables,
                    *span,
                )
            }
            LValue::IndexedField {
                name,
                indexes,
                fields,
                span,
            } => {
                if constants.contains_key(name) {
                    return Err(runtime_error(*span, "constant array cannot be changed"));
                }
                let mut values = Vec::with_capacity(indexes.len());
                for index in indexes {
                    match self.eval(
                        index,
                        declarations,
                        variables,
                        constants,
                        routines,
                        executed_steps,
                        control,
                    )? {
                        Value::Integer(value) => values.push(value),
                        _ => return Err(runtime_error(*span, "array index must be an integer")),
                    }
                }
                let element = array_element_cell(
                    name,
                    &values,
                    &self.active_arrays,
                    &self.active_records,
                    variables,
                    *span,
                )?;
                record_field_cell_from_cell(&element, fields, *span)
            }
            LValue::FieldIndex {
                name,
                record_indexes,
                fields,
                indexes,
                span,
            } => {
                let spec = array_spec_for_path(
                    name,
                    fields,
                    declarations,
                    &self.active_arrays,
                    &self.active_records,
                )
                .cloned()
                .ok_or_else(|| runtime_error(*span, "record field is not an array"))?;
                let base = if let Some(record_indexes) = record_indexes {
                    LValue::IndexedField {
                        name: name.clone(),
                        indexes: record_indexes.clone(),
                        fields: fields.clone(),
                        span: *span,
                    }
                } else {
                    LValue::Field {
                        name: name.clone(),
                        fields: fields.clone(),
                        span: *span,
                    }
                };
                let root = self.lvalue_cell(
                    &base,
                    declarations,
                    variables,
                    constants,
                    routines,
                    executed_steps,
                    control,
                )?;
                let mut values = Vec::with_capacity(indexes.len());
                for index in indexes {
                    match self.eval(
                        index,
                        declarations,
                        variables,
                        constants,
                        routines,
                        executed_steps,
                        control,
                    )? {
                        Value::Integer(value) => values.push(value),
                        _ => return Err(runtime_error(*span, "array index must be an integer")),
                    }
                }
                array_cell_at(&root, &spec, &values, &self.active_records, name, *span)
            }
            LValue::Field { name, fields, span } => {
                if constants.contains_key(name) {
                    return Err(runtime_error(*span, "constant record cannot be changed"));
                }
                if !declarations.contains_key(name) {
                    return Err(runtime_error(*span, format!("undeclared record `{name}`")));
                }
                record_field_cell(name, fields, variables, *span)
            }
        }
    }
}
pub(super) fn statement_span(statement: &Stmt) -> &Span {
    match statement {
        Stmt::Assign { span, .. }
        | Stmt::Read { span, .. }
        | Stmt::Write { span, .. }
        | Stmt::While { span, .. }
        | Stmt::RepeatUntil { span, .. }
        | Stmt::Counted { span, .. }
        | Stmt::For { span, .. }
        | Stmt::Call { span, .. }
        | Stmt::Return { span, .. }
        | Stmt::Terminate { span }
        | Stmt::If { span, .. }
        | Stmt::Draw { span, .. }
        | Stmt::OpenFile { span, .. }
        | Stmt::ReadFile { span, .. }
        | Stmt::WriteFile { span, .. }
        | Stmt::CloseFile { span, .. } => span,
    }
}

pub(super) fn set_variable(
    variables: &mut HashMap<String, VariableCell>,
    name: &str,
    value: Value,
) {
    if let Some(cell) = variables.get(name) {
        *cell.borrow_mut() = Some(value);
    } else {
        variables.insert(name.to_owned(), Rc::new(RefCell::new(Some(value))));
    }
}

pub(super) fn make_array_value(spec: &ArraySpec) -> Value {
    let total = spec.dimensions.iter().product::<usize>();
    Value::Array((0..total).map(|_| Rc::new(RefCell::new(None))).collect())
}

pub(super) fn make_record_value(
    type_id: u16,
    definitions: &HashMap<u16, RecordDefinition>,
) -> Value {
    let fields = definitions
        .get(&type_id)
        .map(|definition| {
            definition
                .fields
                .iter()
                .map(|(name, field)| {
                    let initial = if let Some(spec) = &field.array_spec {
                        Some(make_array_value(spec))
                    } else if let Type::Record(nested_type) = field.ty {
                        Some(make_record_value(nested_type, definitions))
                    } else {
                        None
                    };
                    (name.clone(), Rc::new(RefCell::new(initial)))
                })
                .collect()
        })
        .unwrap_or_default();
    Value::Record { type_id, fields }
}

pub(super) fn record_field_cell(
    root_name: &str,
    path: &[String],
    variables: &HashMap<String, VariableCell>,
    span: Span,
) -> Result<VariableCell, RuntimeError> {
    let root = variables
        .get(root_name)
        .cloned()
        .ok_or_else(|| runtime_error(span, format!("record `{root_name}` is uninitialized")))?;
    record_field_cell_from_cell(&root, path, span)
}

pub(super) fn record_field_cell_from_cell(
    root: &VariableCell,
    path: &[String],
    span: Span,
) -> Result<VariableCell, RuntimeError> {
    let mut value = root
        .borrow()
        .clone()
        .ok_or_else(|| runtime_error(span, "record is uninitialized"))?;
    for (index, field_name) in path.iter().enumerate() {
        let Value::Record { fields, .. } = value else {
            return Err(runtime_error(
                span,
                format!("cannot select field `{field_name}` from a non-record value"),
            ));
        };
        let cell = fields
            .get(field_name)
            .cloned()
            .ok_or_else(|| runtime_error(span, format!("record has no field `{field_name}`")))?;
        if index + 1 == path.len() {
            return Ok(cell);
        }
        value = cell.borrow().clone().ok_or_else(|| {
            runtime_error(
                span,
                format!("nested record field `{field_name}` is uninitialized"),
            )
        })?;
    }
    Err(runtime_error(span, "record field path is empty"))
}

pub(super) fn copy_array_value(value: Value, span: Span) -> Result<Value, RuntimeError> {
    let Value::Array(cells) = value else {
        return Err(runtime_error(span, "array value is invalid"));
    };
    Ok(Value::Array(
        cells
            .iter()
            .map(|cell| Rc::new(RefCell::new(cell.borrow().as_ref().map(clone_value_deep))))
            .collect(),
    ))
}

pub(super) fn character_array_from_text(
    text: &str,
    span: Span,
) -> Result<(Value, ArraySpec), RuntimeError> {
    if text.chars().count() >= 1_000_000 {
        return Err(runtime_error(
            span,
            "text argument is too large for an array",
        ));
    }
    let mut cells = text
        .chars()
        .map(|character| Rc::new(RefCell::new(Some(Value::Character(character)))))
        .collect::<Vec<_>>();
    cells.push(Rc::new(RefCell::new(Some(Value::Character('\0')))));
    let size = cells.len();
    Ok((
        Value::Array(cells),
        ArraySpec {
            element_type: Type::Character,
            dimensions: vec![size],
        },
    ))
}

pub(super) fn array_element_cell(
    name: &str,
    indexes: &[i64],
    arrays: &HashMap<String, ArraySpec>,
    record_types: &HashMap<u16, RecordDefinition>,
    variables: &mut HashMap<String, VariableCell>,
    span: Span,
) -> Result<VariableCell, RuntimeError> {
    let spec = arrays
        .get(name)
        .ok_or_else(|| runtime_error(span, format!("`{name}` is not a declared array")))?;
    if let Some(root) = variables.get(name) {
        return array_cell_at(root, spec, indexes, record_types, name, span);
    }
    let root = variables
        .entry(name.to_owned())
        .or_insert_with(|| Rc::new(RefCell::new(Some(make_array_value(spec)))));
    array_cell_at(root, spec, indexes, record_types, name, span)
}

fn array_cell_at(
    root: &VariableCell,
    spec: &ArraySpec,
    indexes: &[i64],
    record_types: &HashMap<u16, RecordDefinition>,
    name: &str,
    span: Span,
) -> Result<VariableCell, RuntimeError> {
    if indexes.len() != spec.dimensions.len() {
        return Err(runtime_error(
            span,
            format!(
                "array `{name}` expects {} index values but received {}",
                spec.dimensions.len(),
                indexes.len()
            ),
        ));
    }
    let mut offset = 0usize;
    for (index, dimension) in indexes.iter().zip(&spec.dimensions) {
        if *index < 1 || usize::try_from(*index).map_or(true, |index| index > *dimension) {
            return Err(runtime_error(
                span,
                format!("array index out of bounds in `{name}`"),
            ));
        }
        offset = offset
            .checked_mul(*dimension)
            .and_then(|offset| offset.checked_add(*index as usize - 1))
            .ok_or_else(|| runtime_error(span, "array index overflow"))?;
    }
    let array = root.borrow();
    let Some(Value::Array(elements)) = array.as_ref() else {
        return Err(runtime_error(
            span,
            format!("`{name}` has invalid array storage"),
        ));
    };
    let cell = elements
        .get(offset)
        .cloned()
        .ok_or_else(|| runtime_error(span, format!("array index out of bounds in `{name}`")))?;
    if cell.borrow().is_none()
        && let Type::Record(type_id) = spec.element_type
    {
        *cell.borrow_mut() = Some(make_record_value(type_id, record_types));
    }
    Ok(cell)
}

pub(super) fn runtime_lvalue_type(
    target: &LValue,
    declarations: &HashMap<String, (Type, Span)>,
    record_types: &HashMap<u16, RecordDefinition>,
) -> Result<Type, RuntimeError> {
    match target {
        LValue::FieldIndex {
            name,
            record_indexes,
            fields,
            span,
            ..
        } => {
            let base = if let Some(record_indexes) = record_indexes {
                LValue::IndexedField {
                    name: name.clone(),
                    indexes: record_indexes.clone(),
                    fields: fields.clone(),
                    span: *span,
                }
            } else {
                LValue::Field {
                    name: name.clone(),
                    fields: fields.clone(),
                    span: *span,
                }
            };
            runtime_lvalue_type(&base, declarations, record_types).and_then(|ty| {
                array_element_type(ty)
                    .ok_or_else(|| runtime_error(*span, "record field is not an array"))
            })
        }
        LValue::Variable { name, span } => declarations
            .get(name)
            .map(|(ty, _)| *ty)
            .ok_or_else(|| runtime_error(*span, format!("undeclared variable {name}"))),
        LValue::Index { name, span, .. } => declarations
            .get(name)
            .and_then(|(ty, _)| array_element_type(*ty))
            .ok_or_else(|| runtime_error(*span, format!("`{name}` is not an array"))),
        LValue::IndexedField {
            name, fields, span, ..
        } => {
            let Some((Type::RecordArray(type_id), _)) = declarations.get(name) else {
                return Err(runtime_error(
                    *span,
                    format!("`{name}` is not an array of records"),
                ));
            };
            let mut ty = Type::Record(*type_id);
            for (index, field_name) in fields.iter().enumerate() {
                let Type::Record(type_id) = ty else {
                    return Err(runtime_error(
                        *span,
                        format!("`{field_name}` is selected from a non-record value"),
                    ));
                };
                let definition = record_types.get(&type_id).ok_or_else(|| {
                    runtime_error(*span, format!("record type {type_id} is unavailable"))
                })?;
                let field = definition.fields.get(field_name).ok_or_else(|| {
                    runtime_error(
                        *span,
                        format!("record `{}` has no field `{field_name}`", definition.name),
                    )
                })?;
                ty = field.ty;
                if index + 1 < fields.len() && field.array_spec.is_some() {
                    return Err(runtime_error(
                        *span,
                        "an array record field must be indexed before selecting a nested field",
                    ));
                }
            }
            Ok(ty)
        }
        LValue::Field { name, fields, span } => {
            let Some((root_type, _)) = declarations.get(name) else {
                return Err(runtime_error(*span, format!("undeclared record `{name}`")));
            };
            let mut ty = *root_type;
            for (index, field_name) in fields.iter().enumerate() {
                let Type::Record(type_id) = ty else {
                    return Err(runtime_error(
                        *span,
                        format!("`{field_name}` is selected from a non-record value"),
                    ));
                };
                let definition = record_types.get(&type_id).ok_or_else(|| {
                    runtime_error(*span, format!("record type {type_id} is unavailable"))
                })?;
                let field = definition.fields.get(field_name).ok_or_else(|| {
                    runtime_error(
                        *span,
                        format!("record `{}` has no field `{field_name}`", definition.name),
                    )
                })?;
                ty = field.ty;
                if index + 1 < fields.len() && field.array_spec.is_some() {
                    return Err(runtime_error(
                        *span,
                        "an array record field must be indexed before selecting a nested field",
                    ));
                }
            }
            Ok(ty)
        }
    }
}

pub(super) fn read_character_array(
    cells: &[VariableCell],
    spec: &ArraySpec,
    input: &str,
) -> Result<(), String> {
    if spec.element_type != Type::Character || spec.dimensions.len() != 1 {
        return Err("text input requires a one-dimensional character array".to_owned());
    }
    let text = input.trim_end_matches(['\r', '\n']);
    if text.chars().count() >= cells.len() {
        return Err(
            "input text does not fit in the character array with its terminator".to_owned(),
        );
    }
    for cell in cells {
        *cell.borrow_mut() = Some(Value::Character('\0'));
    }
    for (cell, character) in cells.iter().zip(text.chars()) {
        *cell.borrow_mut() = Some(Value::Character(character));
    }
    Ok(())
}

#[cfg(test)]
mod memory_optimization_tests {
    use super::{
        Rc, RefCell, Span, Value, character_array_from_text, character_array_text,
        read_character_array, write_character_array,
    };

    #[test]
    pub(super) fn character_array_text_conversion_preserves_unicode_and_terminators() {
        let span = Span::default();
        let (value, spec) = character_array_from_text("aç🙂", span).unwrap();
        assert_eq!(character_array_text(&value, span).unwrap(), "aç🙂");
        assert_eq!(spec.dimensions, vec![4]);

        let target = Rc::new(RefCell::new(Some(value)));
        write_character_array(&target, "é🙂", span).unwrap();
        assert_eq!(
            character_array_text(target.borrow().as_ref().unwrap(), span).unwrap(),
            "é🙂"
        );

        let mut target_value = target.borrow_mut();
        let Some(Value::Array(cells)) = target_value.as_mut() else {
            panic!("text conversion should create a character array");
        };
        read_character_array(cells, &spec, "xç\n").unwrap();
        assert_eq!(
            character_array_text(target_value.as_ref().unwrap(), span).unwrap(),
            "xç"
        );
    }
}
