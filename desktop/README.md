# Facturador (escritorio)

Cliente de escritorio en Rust, con interfaz gráfica en **egui**, para el sistema de facturación multiusuario. No guarda datos localmente: inicia sesión contra el backend (API REST) y trabaja siempre sobre la cuenta seleccionada, igual que el cliente web.

## Características

- **Inicio de sesión**: servidor, usuario, contraseña e idioma (español o inglés). La URL del servidor se toma de la variable de entorno `FACTURAS_API_URL` o, si no existe, de `http://localhost:8080`. La sesión (URL del servidor, token JWT de 1 hora, vencimiento y refresh token) se guarda en el llavero del sistema (servicio `facturador`) y se retoma al abrir la aplicación si el token sigue vigente; si venció, se pide iniciar sesión de nuevo con la URL ya rellenada. Sin llavero disponible la aplicación funciona igual, solo que no recuerda la sesión (no hay respaldo en archivos). Cinco minutos antes de que venza el token aparece un aviso con cuenta regresiva: «Mantener sesión» renueva el token con el refresh token y «Cerrar sesión» sale; al llegar a cero la sesión se cierra. Cerrar sesión revoca la sesión en el servidor y borra lo guardado. Si el servidor responde que la sesión venció, la aplicación vuelve a la pantalla de inicio de sesión.
- **Seguridad** (Configuración > Seguridad): correo de recuperación con código de verificación y verificación en dos pasos (TOTP) con código QR o clave secreta copiable; solo se activa con el correo verificado. Con la verificación activa, el inicio de sesión pide el código de 6 dígitos; «Perdí mi segundo factor» envía un código al correo, y entrar con él desactiva la verificación y abre Seguridad para configurarla de nuevo.
- **Cuentas**: cada usuario tiene su propia cuenta (clientes, impuestos, facturas, adjuntos y configuración). El selector de cuenta muestra «Mi cuenta» y las cuentas que otros usuarios compartieron contigo.
- **Modo solo lectura**: al abrir una cuenta compartida aparece el aviso «Solo lectura · cuenta compartida por …» y se ocultan o desactivan las acciones de crear, editar y eliminar, el editor de facturas, el alta rápida de clientes y la carga o eliminación de adjuntos. Se puede consultar, ver el estado de las facturas (sin cambiarlo), descargar en PDF, exportar (ZIP en Facturas, CSV en Inicio), administrar sus propias exportaciones en Exportaciones y abrir adjuntos (por ejemplo, el contador revisando la información).
- **Compartir**: da acceso de lectura a tu cuenta indicando el nombre de usuario de la otra persona, consulta quién tiene acceso y quítaselo cuando quieras (con confirmación). También lista las cuentas compartidas contigo para abrirlas.
- **Usuarios** (solo administradores): lista de usuarios y alta de nuevos usuarios con nombre de usuario, nombre visible, contraseña y rol (usuario o administrador).
- **Idiomas**: toda la interfaz, el CSV y el PDF de la factura están en español e inglés (el PDF usa el idioma configurado en la cuenta). Antes de entrar se usa el idioma elegido en la pantalla de inicio de sesión; después, el idioma guardado en la configuración de tu cuenta. Los mensajes del servidor llegan en el mismo idioma.
- **Navegación**: barra superior con Inicio, Facturas, Exportaciones, Clientes, Impuestos, Compartir, Usuarios (administradores) y Configuración, el botón «Crear factura» y el cambio de tema. Mientras haya un borrador o una factura en edición aparece su propia pestaña (con `•` si tiene cambios sin guardar).
- **Inicio**: indicadores del mes, facturado total, gráfico de los últimos 6 meses (en la divisa configurada), últimas facturas y exportación a CSV.
- **Facturas**: búsqueda con filtros explícitos (N.º de factura, RIF/documento del cliente, rango de fechas), paginación de 25 en 25 y suma de resultados. Cada fila tiene una casilla de selección y la cabecera una casilla maestra que selecciona o deselecciona todas las facturas de los resultados (en todas las páginas); se muestra parcial cuando solo hay algunas. La selección se conserva al cambiar de página y se reinicia al buscar o cambiar los filtros. Junto al botón **Exportar** se ve cuántas hay seleccionadas.
- **Exportar**: sin facturas seleccionadas avisa «No has seleccionado ninguna factura.» y no envía nada. Con selección, pide al servidor que prepare en segundo plano el ZIP con la matriz en Excel y, por cada factura, su recibo en PDF y sus adjuntos, y avisa «Estamos procesando su reporte» (en inglés, «We are processing your report»). No pide dónde guardar: el archivo se descarga después desde Exportaciones. Se envía la hora local (`AAAA-MM-DDTHH:MM:SS`) para nombrar el archivo, p. ej. `facturador-20261121T153000.zip`. El botón «Ver exportaciones» lleva a esa sección.
- **Exportaciones**: lista, de la más reciente a la más antigua, las exportaciones que pediste en la cuenta activa (también en cuentas compartidas contigo; cada usuario ve solo las suyas): archivo, fecha y hora de la solicitud (hora local), cantidad de facturas, tamaño (p. ej. `1,5 MB` en español y `1.5 MB` en inglés), «Disponible hasta» («Available until»: fecha y hora local hasta la que se puede descargar, 48 horas después de finalizar; `—` si no aplica) y estado: «Procesando», «Finalizado», «Fallido» o «Expirado» (en inglés «Processing», «Finished», «Failed», «Expired»; un estado desconocido se muestra como «Fallido»). Pasadas 48 horas el servidor borra el ZIP y la exportación queda como «Expirado», sin «Descargar». «Descargar» aparece solo cuando está finalizada: pide dónde guardar sugiriendo el nombre del archivo y lo descarga del servidor; si justo expiró (el servidor responde `410 export.expired`), muestra el mensaje del servidor y recarga la lista. «Eliminar» funciona en cualquier estado, con confirmación; si todavía se estaba procesando, se cancela. Mientras alguna esté «Procesando» y la sección esté abierta, la lista se actualiza sola cada 3 segundos; deja de hacerlo cuando ninguna está en proceso. Si el servidor no responde mientras se actualiza sola, avisa una sola vez por caída (no cada 3 segundos) y vuelve a avisar solo si falla de nuevo después de una actualización correcta. También se puede actualizar con «Actualizar» (sus errores siempre se muestran).
- **Estado de pago**: cada factura es «Pendiente» (al crearla), «Pagada» o «Anulada», con su etiqueta de color en la lista y en el detalle. El dueño de la cuenta lo cambia desde el menú `…` de la fila («Cambiar estado») o desde el detalle; editar la factura no cambia su estado. Un servidor antiguo que no envía el estado se muestra como «Pendiente».
- **Impuestos**: catálogo administrable (nombre, tasa %, activo, aplicar por defecto). Cada impuesto se calcula sobre el subtotal. Las facturas guardan una copia del nombre y la tasa, así que editar, desactivar o eliminar un impuesto no altera facturas ya emitidas.
- **Facturas en varias divisas**: cada factura guarda su divisa, su tasa de cambio y la divisa en la que está expresada esa tasa (la configurada al crearla). La tasa se escribe como cuánto vale 1 unidad de la divisa configurada en la divisa de la factura: 1 USD = 40,15 VES. Al elegir una divisa se sugiere la última tasa usada entre esas dos divisas. Inicio, la suma de resultados y el CSV muestran los montos en la divisa configurada cuando se conocen con exactitud; el resto se suma aparte por divisa, sin convertir con tasas supuestas.
- **Editor de facturas**: formulario a la izquierda y vista previa en vivo a la derecha, con los mismos totales que se guardarán. Con la ventana estrecha (menos de ~1210 px) se alterna entre «Editar» y «Vista previa». En todas las notas el número es de solo lectura (vista previa del que asigna el servidor al guardar, p. ej. `000008`); las notas de cobro eligen entre fiscal y no fiscal (secuencia propia `NF-000001`) y las de pago tienen su propia secuencia y un campo obligatorio «Referencia del proveedor». La vista previa muestra el sello COBRADA/PAGADA (con fecha y referencia del movimiento bancario si está conciliada) junto a los totales y la marca de agua ANULADA. Selector de fecha con calendario, buscador de clientes, alta rápida de cliente, notas y adjuntos. `Enter` en la descripción de un concepto pasa a la línea siguiente. Atajo `Ctrl+S` para guardar y aviso antes de descartar cambios sin guardar (también al cerrar la ventana, cambiar de cuenta o cerrar sesión).
- **Adjuntos**: los archivos elegidos se suben al servidor al guardar la factura. Para abrir un adjunto, la aplicación lo descarga a una carpeta temporal y lo abre con la aplicación del sistema.
- **Estados del editor**: «Borrador» (factura nueva sin guardar), «Cambios sin guardar» (factura abierta en el editor con cambios) y «Emitida» (factura guardada).
- **Detalle de factura**: la misma hoja que la vista previa del editor, en una ventana de solo lectura con acceso a descargar en PDF, editar, eliminar, cambiar el estado y abrir adjuntos.
- **Descargar**: pide dónde guardar el archivo (sugiere `factura-000001.pdf`) y descarga del servidor la factura en PDF, con el mismo formato que la web: encabezado del emisor, datos del cliente, tabla de conceptos, impuestos, total, equivalente en la divisa de la tasa, notas y numeración de páginas.
- **Clientes**: búsqueda instantánea por nombre, documento, email o ciudad, filtro por tipo de documento, cantidad de facturas por cliente y acceso directo a sus facturas. El servidor impide eliminar un cliente con facturas y la aplicación muestra su mensaje.
- **Configuración** (por cuenta, guardada en el servidor): idioma, tema claro/oscuro, divisa (cambiarla nunca modifica las facturas existentes) y datos del emisor que aparecen en el PDF de la factura. En una cuenta compartida se muestra en solo lectura.

## Requisitos

- Rust 1.88 o superior (edición 2024)
- El backend del proyecto en ejecución (carpeta `backend/`) y un usuario creado por un administrador
- En Linux: un escritorio con `xdg-desktop-portal` (GNOME, KDE, etc.) para los diálogos de archivos y `xdg-open` para abrir facturas y adjuntos

## Compilar y ejecutar

```bash
cargo run
```

Con otro servidor:

```bash
FACTURAS_API_URL=https://facturas.ejemplo.com cargo run
```

Modo release:

```bash
cargo build --release
./target/release/facturador
```

La URL se puede cambiar también en la pantalla de inicio de sesión. Se acepta con o sin el sufijo `/api/v1`.

## Pruebas

```bash
cargo test
```

Cubren las reglas de montos, divisas y formato, el modo solo lectura, el vencimiento de la sesión, el idioma activo, la orquestación de adjuntos al guardar, la exportación CSV en ambos idiomas, el estado de pago (valores del contrato y estado por defecto), la selección de facturas, que exportar sin selección no llame al servidor, la solicitud de exportación con la hora local, las exportaciones (estados, incluido «Expirado», etiquetas en ambos idiomas, tamaño legible, fecha local, «Disponible hasta», descarga que no guarda nada si falla, `410 export.expired`, eliminación, cuándo recargar la lista y un solo aviso por caída mientras se actualiza sola), que los archivos de idioma tengan las mismas claves, y el adaptador HTTP contra un servidor falso local (rutas, cabeceras `Authorization` y `Accept-Language`, JSON y mensajes de error).

## Estructura del proyecto

```
locales/
├── es.json                  # Textos en español
└── en.json                  # Textos en inglés
src/
├── main.rs                  # Punto de entrada y composición de dependencias
├── domain/                  # Modelos y reglas puras: montos, divisas, formato, idioma, roles
├── application/
│   ├── ports.rs             # Interfaces que la aplicación necesita (API, archivos)
│   ├── services.rs          # Casos de uso: clientes, impuestos, facturas, exportaciones, adjuntos, configuración, compartir, usuarios
│   ├── session.rs           # Inicio de sesión, retomar sesión, refresh, cuentas y cuenta activa
│   └── error.rs             # Errores de la aplicación
├── infrastructure/
│   ├── http/                # Cliente del API REST (rutas, DTOs, errores)
│   ├── export.rs            # CSV de Inicio
│   └── files.rs             # Carpeta temporal y apertura de archivos con el sistema
├── i18n/                    # Traducciones: t(), t_with() y claves
└── ui/
    ├── app.rs               # Estado, sesión, navegación, modales y notificaciones
    ├── theme.rs             # Paleta (claro/oscuro), colores del papel y estilos
    ├── widgets.rs           # Componentes reutilizables
    ├── document.rs          # Hoja de la factura: vista previa del editor y detalle
    ├── date_field.rs        # Campo de fecha con calendario
    ├── selection.rs         # Selección de facturas para exportar
    └── views/               # Inicio de sesión, Inicio, Facturas, Exportaciones, Editor, Clientes, Impuestos, Compartir, Usuarios, Configuración
```

Las decisiones de diseño y las reglas que antes estaban en comentarios del código están en `docs/comments/desktop.md`. El contrato del API está en `docs/comments/api-contract.md`.

## Archivos locales

La aplicación solo escribe en la carpeta temporal del sistema (`facturador/attachments/` para los adjuntos descargados); los PDF y los ZIP descargados desde Exportaciones se guardan donde elijas. Los datos viven en el servidor.

## Licencia

MIT
