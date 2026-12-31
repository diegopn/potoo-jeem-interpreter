use super::expressions::*;
use super::grammar::*;
use super::*;

impl Parser<'_> {
    pub(super) fn parse_routine(
        &mut self,
        line: &SourceLine,
        header: &str,
        is_function: bool,
        nested: bool,
    ) -> Result<(), Diagnostic> {
        if nested || self.in_routine {
            return Err(diagnostic(
                span(line, 1),
                "routine definitions must be at program level",
            ));
        }
        let (name, parameters, return_type) = parse_routine_header(
            line,
            header,
            is_function,
            &self.record_names,
            &self.type_aliases,
        )?;
        if self.routines.contains_key(&name)
            || self.declarations.contains_key(&name)
            || self.constants.contains_key(&name)
            || self.record_names.contains_key(&name)
            || self.type_aliases.contains_key(&name)
        {
            return Err(diagnostic(
                span(line, 1),
                format!("duplicate program name `{name}`"),
            ));
        }
        let visible_globals = self.declarations.clone();
        let visible_constants = self.constants.clone();
        let visible_arrays = self.arrays.clone();
        let mut local_declarations = HashMap::new();
        for parameter in &parameters {
            local_declarations.insert(parameter.name.clone(), (parameter.ty, span(line, 1)));
        }
        self.local_declarations = Some(local_declarations);
        self.local_arrays = Some(HashMap::new());
        self.local_constants = Some(HashMap::new());
        self.local_constant_spans = Some(HashMap::new());
        self.in_routine = true;
        self.at += 1;
        let routine_body = (|| {
            self.open_brace()?;
            self.block(true)
        })();
        self.in_routine = false;
        let declarations = self.local_declarations.take().unwrap_or_default();
        let arrays = self.local_arrays.take().unwrap_or_default();
        let constants = self.local_constants.take().unwrap_or_default();
        let constant_spans = self.local_constant_spans.take().unwrap_or_default();
        let statements = routine_body?;
        self.routines.insert(
            name.clone(),
            Routine {
                parameters,
                return_type,
                visible_globals,
                visible_constants,
                constants,
                constant_spans,
                visible_arrays,
                declarations,
                arrays,
                statements,
                span: span(line, 1),
            },
        );
        Ok(())
    }

    pub(super) fn parse_type_declaration(
        &mut self,
        line: &SourceLine,
        header: &str,
        nested: bool,
    ) -> Result<(), Diagnostic> {
        let Some((name, type_source)) = header.split_once(':') else {
            return Err(diagnostic(span(line, 1), "type declaration needs `:`"));
        };
        if type_source.trim().starts_with("صفيفة") {
            if nested || self.in_routine {
                return Err(diagnostic(
                    span(line, 1),
                    "type aliases must be declared at program level",
                ));
            }
            let name = name.trim();
            if !valid_name(name)
                || self.record_names.contains_key(name)
                || self.type_aliases.contains_key(name)
                || self.declarations.contains_key(name)
                || self.constants.contains_key(name)
                || self.routines.contains_key(name)
            {
                return Err(diagnostic(
                    span(line, 1),
                    "invalid or duplicate type alias name",
                ));
            }
            let constants = self.visible_constants();
            let (ty, array_spec) = parse_declaration_type(
                line,
                type_source.trim(),
                &self.record_names,
                &self.type_aliases,
                &constants,
                &self.libraries,
            )?;
            self.type_aliases
                .insert(name.to_owned(), TypeAlias { ty, array_spec });
            self.at += 1;
            return Ok(());
        }
        self.parse_record_type(line, header, nested)
    }

    pub(super) fn register_builtin_library(
        &mut self,
        line: &SourceLine,
        library: &str,
    ) -> Result<(), Diagnostic> {
        match library {
            "رياضيات" => {
                for (name, value) in [
                    ("بي", Value::Real(3.141593)),
                    ("صفر", Value::Integer(0)),
                    ("أكبر_عدد_صغير", Value::Integer(1 << 15)),
                    ("أكبر_عدد_صحيح", Value::Integer(1 << 31)),
                    ("أكبر_عدد_حقيقي", Value::Real(1.7_f64.powi(308))),
                    ("أصغر_عدد_حقيقي", Value::Real(1.7_f64.powi(-308))),
                ] {
                    if self.constants.contains_key(name)
                        || self.declarations.contains_key(name)
                        || self.routines.contains_key(name)
                    {
                        return Err(diagnostic(
                            span(line, 1),
                            format!("duplicate declaration `{name}` from library `{library}`"),
                        ));
                    }
                    self.constants.insert(name.to_owned(), value);
                }
            }
            "حروف" => {
                self.insert_builtin_array_alias(
                    line,
                    "كلمة",
                    Type::CharacterArray,
                    Type::Character,
                    64,
                )?;
            }
            "ألوان" => {
                let type_id = self.insert_builtin_record(
                    line,
                    "لون",
                    [
                        ("ح", Type::Integer),
                        ("خ", Type::Integer),
                        ("ز", Type::Integer),
                    ],
                )?;
                self.insert_builtin_array_alias(
                    line,
                    "لوحة_ألوان",
                    Type::RecordArray(type_id),
                    Type::Record(type_id),
                    64,
                )?;
                self.insert_builtin_array_alias(
                    line,
                    "اسم",
                    Type::CharacterArray,
                    Type::Character,
                    255,
                )?;
                if self.constants.contains_key("عدد_الألوان_الأعظمي") {
                    return Err(diagnostic(
                        span(line, 1),
                        "duplicate color-library constant",
                    ));
                }
                self.constants
                    .insert("عدد_الألوان_الأعظمي".to_owned(), Value::Integer(64));
            }
            "الأعداد العقدية" => {
                self.insert_builtin_record(line, "عقدي", [("ح", Type::Real), ("خ", Type::Real)])?;
            }
            "المترادفات" => {}
            _ => {}
        }
        Ok(())
    }

    pub(super) fn insert_builtin_record<const N: usize>(
        &mut self,
        line: &SourceLine,
        name: &str,
        field_specs: [(&str, Type); N],
    ) -> Result<u16, Diagnostic> {
        if self.record_names.contains_key(name)
            || self.type_aliases.contains_key(name)
            || self.declarations.contains_key(name)
            || self.constants.contains_key(name)
            || self.routines.contains_key(name)
        {
            return Err(diagnostic(
                span(line, 1),
                format!("duplicate type name `{name}`"),
            ));
        }
        let type_id = self
            .record_types
            .keys()
            .copied()
            .max()
            .unwrap_or(0)
            .checked_add(1)
            .ok_or_else(|| diagnostic(span(line, 1), "too many record types"))?;
        let fields = field_specs
            .into_iter()
            .map(|(name, ty)| {
                (
                    name.to_owned(),
                    RecordField {
                        ty,
                        array_spec: None,
                    },
                )
            })
            .collect();
        self.record_names.insert(name.to_owned(), type_id);
        self.record_types.insert(
            type_id,
            RecordDefinition {
                name: name.to_owned(),
                fields,
            },
        );
        Ok(type_id)
    }

    pub(super) fn insert_builtin_array_alias(
        &mut self,
        line: &SourceLine,
        name: &str,
        ty: Type,
        element_type: Type,
        length: usize,
    ) -> Result<(), Diagnostic> {
        if self.type_aliases.contains_key(name)
            || self.record_names.contains_key(name)
            || self.declarations.contains_key(name)
            || self.constants.contains_key(name)
            || self.routines.contains_key(name)
        {
            return Err(diagnostic(
                span(line, 1),
                format!("duplicate type alias `{name}`"),
            ));
        }
        self.type_aliases.insert(
            name.to_owned(),
            TypeAlias {
                ty,
                array_spec: Some(ArraySpec {
                    element_type,
                    dimensions: vec![length],
                }),
            },
        );
        Ok(())
    }

    pub(super) fn parse_record_type(
        &mut self,
        line: &SourceLine,
        header: &str,
        nested: bool,
    ) -> Result<(), Diagnostic> {
        if nested || self.in_routine {
            return Err(diagnostic(
                span(line, 1),
                "record types must be declared at program level",
            ));
        }
        let Some((name, kind_source)) = header.split_once(':') else {
            return Err(diagnostic(
                span(line, 1),
                "record type header needs `: مركب`, `سجل`, `كيان`, or `وحدة`",
            ));
        };
        let name = name.trim();
        if !valid_name(name)
            || self.record_names.contains_key(name)
            || self.type_aliases.contains_key(name)
            || self.declarations.contains_key(name)
            || self.constants.contains_key(name)
            || self.routines.contains_key(name)
        {
            return Err(diagnostic(
                span(line, 1),
                "invalid or duplicate record type name",
            ));
        }

        self.at += 1;
        let mut kind = kind_source.trim().to_owned();
        if kind.is_empty() {
            self.skip_ignored();
            let kind_line = self.lines.get(self.at).ok_or_else(|| {
                diagnostic(span(line, 1), "record type needs a record body marker")
            })?;
            kind = kind_line.text.trim().to_owned();
            self.at += 1;
        }
        let inline_open = kind.ends_with('{');
        if inline_open {
            kind.pop();
            kind = kind.trim().to_owned();
        }
        if !matches!(kind.as_str(), "مركب" | "سجل" | "كيان" | "وحدة") {
            return Err(diagnostic(
                span(line, 1),
                "record body marker must be `مركب`, `سجل`, `كيان`, or `وحدة`",
            ));
        }
        if !inline_open {
            self.open_brace()?;
        }

        let mut fields = HashMap::new();
        let mut closed = false;
        while self.at < self.lines.len() {
            let field_line = self.lines[self.at].clone();
            let text = field_line.text.trim();
            if text.is_empty() || text.starts_with("!!") {
                self.at += 1;
                continue;
            }
            if text == "}" {
                self.at += 1;
                closed = true;
                break;
            }
            let Some((field_names, type_source)) = text.split_once(':') else {
                return Err(diagnostic(
                    span(&field_line, 1),
                    "record field declaration needs `: <type>`",
                ));
            };
            let constants = self.visible_constants();
            let (ty, array_spec) = parse_declaration_type(
                &field_line,
                type_source.trim(),
                &self.record_names,
                &self.type_aliases,
                &constants,
                &self.libraries,
            )?;
            for field_name in field_names.split(['،', ',']).map(str::trim) {
                if !valid_name(field_name) {
                    return Err(diagnostic(
                        span(&field_line, 1),
                        "invalid record field name",
                    ));
                }
                if fields
                    .insert(
                        field_name.to_owned(),
                        RecordField {
                            ty,
                            array_spec: array_spec.clone(),
                        },
                    )
                    .is_some()
                {
                    return Err(diagnostic(
                        span(&field_line, 1),
                        format!("duplicate record field `{field_name}`"),
                    ));
                }
            }
            self.at += 1;
        }
        if !closed {
            return Err(diagnostic(
                span(line, 1),
                "record type is missing its closing `}`",
            ));
        }
        if fields.is_empty() {
            return Err(diagnostic(
                span(line, 1),
                "record type needs at least one field",
            ));
        }
        let type_id = self
            .record_types
            .keys()
            .copied()
            .max()
            .unwrap_or(0)
            .checked_add(1)
            .ok_or_else(|| diagnostic(span(line, 1), "too many record types"))?;
        self.record_names.insert(name.to_owned(), type_id);
        self.record_types.insert(
            type_id,
            RecordDefinition {
                name: name.to_owned(),
                fields,
            },
        );
        Ok(())
    }

    pub(super) fn declare(
        &mut self,
        line: &SourceLine,
        declaration: &str,
    ) -> Result<(), Diagnostic> {
        let Some((names, type_name)) = declaration.split_once(':') else {
            return Err(diagnostic(
                span(line, 1),
                "expected `:` and a documented type in variable declaration",
            ));
        };
        let constants = self.visible_constants();
        let (ty, array_spec) = parse_declaration_type(
            line,
            type_name.trim(),
            &self.record_names,
            &self.type_aliases,
            &constants,
            &self.libraries,
        )?;
        for name in names.split(['،', ',']).map(str::trim) {
            if !valid_name(name) {
                return Err(diagnostic(span(line, 1), "invalid Arabic variable name"));
            }
            let collision = self.constants.contains_key(name)
                || self.record_names.contains_key(name)
                || self.type_aliases.contains_key(name)
                || self
                    .local_constants
                    .as_ref()
                    .is_some_and(|constants| constants.contains_key(name))
                || self.routines.contains_key(name);
            let duplicate = if let Some(locals) = &mut self.local_declarations {
                let duplicate = locals
                    .insert(name.to_owned(), (ty, span(line, 1)))
                    .is_some();
                if let Some(spec) = &array_spec {
                    self.local_arrays
                        .get_or_insert_with(HashMap::new)
                        .insert(name.to_owned(), spec.clone());
                }
                duplicate
            } else {
                let duplicate = self
                    .declarations
                    .insert(name.to_owned(), (ty, span(line, 1)))
                    .is_some();
                if let Some(spec) = &array_spec {
                    self.arrays.insert(name.to_owned(), spec.clone());
                }
                duplicate
            };
            if collision || duplicate {
                return Err(diagnostic(
                    span(line, 1),
                    format!("duplicate variable declaration `{name}`"),
                ));
            }
        }
        Ok(())
    }

    pub(super) fn declare_constant(
        &mut self,
        line: &SourceLine,
        declaration: &str,
    ) -> Result<(), Diagnostic> {
        let Some((name, value_source)) = declaration.split_once('=') else {
            return Err(diagnostic(
                span(line, 1),
                "expected `=` in constant declaration",
            ));
        };
        let name = name.trim();
        if !valid_name(name) {
            return Err(diagnostic(span(line, 1), "invalid Arabic constant name"));
        }
        if self.declarations.contains_key(name)
            || self.record_names.contains_key(name)
            || self.type_aliases.contains_key(name)
            || self
                .local_declarations
                .as_ref()
                .is_some_and(|locals| locals.contains_key(name))
            || self.constants.contains_key(name)
            || self
                .local_constants
                .as_ref()
                .is_some_and(|constants| constants.contains_key(name))
            || self.routines.contains_key(name)
        {
            return Err(diagnostic(
                span(line, 1),
                format!("duplicate declaration `{name}`"),
            ));
        }
        let expression = parse_expr(line, value_source.trim())?;
        if let Some(library) = missing_constant_library(&expression, &self.libraries) {
            return Err(diagnostic(
                span(line, 1),
                format!("constant expression requires library `{library}`"),
            ));
        }
        let visible_constants = self.visible_constants();
        let value = eval_constant_expression(&expression, &visible_constants)
            .map_err(|error| diagnostic(span(line, 1), error))?;
        if let Some(local_constants) = &mut self.local_constants {
            local_constants.insert(name.to_owned(), value);
            if let Some(spans) = &mut self.local_constant_spans {
                spans.insert(name.to_owned(), span(line, 1));
            }
        } else {
            self.constant_spans.insert(name.to_owned(), span(line, 1));
            self.constants.insert(name.to_owned(), value);
        }
        Ok(())
    }

    pub(super) fn skip_ignored(&mut self) {
        while let Some(line) = self.lines.get(self.at) {
            let text = line.text.trim();
            if text.is_empty() || text.starts_with("!!") {
                self.at += 1;
            } else {
                break;
            }
        }
    }

    pub(super) fn visible_constants(&self) -> std::borrow::Cow<'_, HashMap<String, Value>> {
        let Some(local) = self
            .local_constants
            .as_ref()
            .filter(|local| !local.is_empty())
        else {
            return std::borrow::Cow::Borrowed(&self.constants);
        };
        let mut visible = self.constants.clone();
        visible.extend(local.clone());
        std::borrow::Cow::Owned(visible)
    }

    pub(super) fn open_brace(&mut self) -> Result<(), Diagnostic> {
        while self.at < self.lines.len() {
            let line = &self.lines[self.at];
            let text = line.text.trim();
            if text.is_empty() || text.starts_with("!!") {
                self.at += 1;
                continue;
            }
            if text == "{" {
                self.at += 1;
                return Ok(());
            }
            return Err(diagnostic(
                span(line, 1),
                "expected `{` on a separate line after the block header",
            ));
        }
        Err(Diagnostic {
            source: None,
            span: Span {
                line: self.lines.last().map_or(1, |line| line.number),
                column: 1,
            },
            message: "expected `{` after block header".to_owned(),
        })
    }
}
