# Nod para el equipo de Trycore

Nod mide tus sesiones de Claude Code: cuánto trabajó el agente, cuánto te esperó, los tokens por tarea, los
permisos negados y tus límites de uso. Los datos se quedan en tu computador mientras no configures un destino
remoto.

## Instalar

Necesitas Claude Code 2.1.296 o más reciente.

Primero elige qué se guarda. Para trabajo recomendamos el nivel `trabajo`, que deja fuera los prompts y las
respuestas. Crea `~/.config/nod/config.json` con esto (si ya existe, agrega solo la clave `privacy`):

```json
{ "privacy": "trabajo" }
```

Después instala el plugin desde la terminal:

```sh
claude plugin marketplace add juanbedoya-trycore/nod
claude plugin install nod@nod --scope user
```

Abre una sesión nueva y escribe `/nod`: muestra el nivel de privacidad, los destinos y las cifras de la sesión.

Para actualizar:

```sh
claude plugin marketplace update nod
claude plugin update nod@nod
```

## Qué se guarda

| Nivel | Prompts, respuestas y rutas | Tu cuenta de Claude | Adónde puede ir |
| --- | --- | --- | --- |
| `trabajo` (recomendado) | No | Correo y organización | Solo a tu computador |
| `redactado` | No | Hash del correo y de la organización | A cualquier destino |
| `completo` (si no configuras nada) | Sí | Correo, nombre y organización | A cualquier destino |

En los tres niveles se guardan los tiempos, los tokens, el nombre del repositorio, las herramientas usadas y la
tarea y la rama, que en `redactado` van como hash. El detalle por campo está en
[la especificación](nod-v1.md).

El hash permite agrupar, pero no es anónimo: quien conozca un correo puede calcular su hash y compararlo. Tenlo en
cuenta antes de enviar eventos a un servidor compartido.

Los eventos se escriben en `~/.local/state/nod/events.jsonl`. `/nod pausa` detiene la entrega, aunque los eventos
siguen en cola. Para que Nod no registre nada, abre Claude Code con `NOD_OFF=1`.

## Asociar el trabajo a una tarea

En un proyecto con el arnés de construcción de Trycore, Nod lee la épica activa y le asocia la sesión. No tienes
que configurar nada. En los demás proyectos usa `/nod tarea <id> [título]`.

## Ver tus métricas

El plugin solo escribe eventos. Para sacar informes instala el collector, que necesita [Rust](https://rustup.rs):

```sh
cargo install --git https://github.com/juanbedoya-trycore/nod nod-collector
nod-collector import ~/.local/state/nod/events.jsonl
nod-collector report --since 7d     # por tarea: tiempos, tokens, permisos y costo
nod-collector profile --since 30d   # tus estadísticas por cuenta
nod-collector limits --format text  # límites de uso
```

Repite `import` cuando quieras cargar lo nuevo: no duplica eventos. Cada comando está explicado en
[el README del collector](../collector/README.md).

Cada persona ve solo sus datos. Nod no incluye un panel del equipo.
