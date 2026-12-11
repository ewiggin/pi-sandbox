# pi-sandbox

[English](README.md) | [Castellano](README.es.md)

Launcher escrito en Rust para ejecutar la distribución autónoma de [Pi](https://github.com/badlogic/pi-mono) en un filesystem mínimo de Linux mediante Bubblewrap. El aislamiento se aplica a Pi y a todos sus procesos descendientes, sin depender de prompts ni extensiones.

El proyecto seleccionado permite escritura, el sandbox dispone de un directorio personal persistente y la red está deshabilitada por defecto. El launcher no instala dependencias, importa credenciales del host ni modifica la configuración de escritorio. Si falla el aislamiento, Pi **no** se ejecuta fuera del sandbox.

## Instalación

Instala la última release para **Linux x86_64**:

```sh
curl -fsSL https://raw.githubusercontent.com/ewiggin/pi-sandbox/main/install.sh | sh
```

El instalador descarga el binario, verifica su checksum SHA-256 y lo instala en `~/.local/bin/pi-sandbox`. Necesita `curl`, `sha256sum` y las herramientas básicas del sistema; no requiere `sudo`, Rust ni Python. Si faltan Pi o Bubblewrap, lo indica sin instalarlos.

Si es necesario, añade el directorio de instalación al `PATH` de la shell:

```sh
export PATH="$HOME/.local/bin:$PATH"
pi-sandbox --check
```

Para actualizar, repite el comando de instalación. El ejecutable se sustituye atómicamente y se conservan las credenciales y sesiones. Para elegir una versión o directorio de instalación:

```sh
curl -fsSL https://raw.githubusercontent.com/ewiggin/pi-sandbox/main/install.sh |
  PI_SANDBOX_VERSION=v0.1.1 PI_SANDBOX_INSTALL_DIR="$HOME/.local/bin" sh
```

Este comando ejecuta código del repositorio. Puedes [revisar el instalador](install.sh) antes de ejecutarlo. Los checksums detectan corrupción, pero no sustituyen una firma ni una fuente de descarga de confianza.

## Requisitos

- Linux con namespaces de usuario habilitados.
- Bubblewrap con soporte para namespaces de usuario y `--disable-userns`.
- La distribución autónoma ELF de Pi, disponible en `PATH` o seleccionada mediante `--pi-dir`. El wrapper npm no es compatible.
- Herramientas del proyecto disponibles en `/usr`. No se montan instalaciones privadas de runtimes de mise, pyenv, npm o similares.

En Arch Linux, instala Bubblewrap con `sudo pacman -S bubblewrap`.

Las dependencias se comprueban antes de abrir el proyecto o crear estado:

```sh
pi-sandbox --check
pi-sandbox --check --pi-dir /ruta/a/distribucion-pi
```

La comprobación muestra las rutas de los ejecutables y devuelve `0` si encuentra Bubblewrap y Pi es un ejecutable ELF, o `1` si faltan dependencias o no son válidas. No ejecuta ninguno de los programas ni verifica versiones, integridad o permisos de namespaces. La compatibilidad de Bubblewrap y los namespaces se comprueba al iniciar el sandbox. `--help` y `--version` del launcher no necesitan estas dependencias.

## Uso

```sh
# Prueba básica sin red ni credenciales
pi-sandbox --project /ruta/al/proyecto -- --version

# Pi interactivo con acceso a la red
pi-sandbox --project /ruta/al/proyecto --network

# Autenticación sin abrir un navegador desde el sandbox
pi-sandbox --project /ruta/al/proyecto --network -- auth login openai-codex --no-browser

# Argumentos de Pi después de --
pi-sandbox --project /ruta/al/proyecto --network -- --model openai-codex/gpt-5.4

# Inspección del entorno sin arrancar Pi
pi-sandbox --project /ruta/al/proyecto --exec /bin/bash --noprofile --norc
```

Sin `--project` se usa el directorio actual. El proyecto siempre se monta en `/workspace`. Elige un modelo disponible en tu cuenta o usa `/model` dentro de Pi. También puedes autenticarte mediante `/login`; pega manualmente los códigos o URL de callback de OAuth cuando se soliciten.

Usa `--pi-dir /ruta/al/directorio/que/contiene/pi` para seleccionar otra distribución autónoma. Actualiza Pi desde el host: su instalación es de solo lectura dentro del sandbox.

### Perfiles de autenticación compartidos

Usa el mismo `--auth-profile NOMBRE` en varios proyectos para reutilizar un login:

```sh
pi-sandbox --project ~/codigo/proyecto-a --auth-profile personal --network
# Dentro de Pi: /login

pi-sandbox --project ~/codigo/proyecto-b --auth-profile personal --network

# Perfil independiente para otra cuenta
pi-sandbox --project ~/codigo/trabajo --auth-profile trabajo --network
```

También es posible autenticarse sin abrir una sesión interactiva de agente:

```sh
pi-sandbox --auth-profile personal --network -- auth login openai-codex --no-browser
```

Solo se comparte un directorio dedicado a credenciales (`auth.json` y sus bloqueos). Los agentes también pueden crear archivos en él. El directorio personal, el historial, la configuración, las extensiones y las skills permanecen separados por proyecto, reglas de exclusión y perfil. Cambiar las exclusiones mantiene el login del perfil, pero selecciona otro directorio personal e historial.

Los perfiles se almacenan en:

```text
~/.local/state/pi-sandbox/auth-profiles/<nombre>/auth.json
```

`--state-root` también cambia esta ubicación. Los nombres admiten entre 1 y 64 caracteres ASCII: letras, números, puntos, guiones y guiones bajos, empezando por letra o número. Los perfiles nuevos están vacíos; no se importan credenciales existentes del host ni de los proyectos.

**Un perfil compartido es un dominio de confianza:** todos los agentes que lo usan pueden leer, modificar o borrar sus credenciales. No compartas perfiles con repositorios no confiables. Cerrar sesión o revocar credenciales afecta a todos los proyectos que usan ese perfil. Utiliza cuentas o claves dedicadas y con límites adecuados.

Sin `--auth-profile`, las credenciales siguen siendo privadas para cada proyecto y conjunto de reglas de exclusión. Los perfiles compartidos no sobrescriben esos logins ni historiales privados.

### Exclusión de rutas

Por defecto se incluye todo el directorio del proyecto. `--project` selecciona una única carpeta base; no añade varios proyectos. Se combinan las reglas de `.pi-sandboxignore` y de todos los argumentos `--ignore`:

```sh
pi-sandbox --ignore .env --ignore secrets/ --network
pi-sandbox --project /ruta/al/proyecto --ignore '*.pem' --network
```

Ejemplo de `.pi-sandboxignore`:

```text
# Nombres a cualquier profundidad
.env
secrets/
*.pem

# Rutas relativas a la raíz del proyecto
config/private.json
src/**/*.key
```

- Se ignoran las líneas vacías y las que empiezan por `#`; se recortan los espacios iniciales y finales. No se lee `.gitignore`.
- Los patrones sin `/` coinciden con nombres a cualquier profundidad. Una `/` final limita la coincidencia a directorios.
- Los patrones que contienen `/` parten de la raíz del proyecto. `*`, `?` y `[abc]` afectan a un componente de la ruta; `**` como componente admite cero o más niveles.
- Pon los globs de la línea de comandos entre comillas para evitar que los expanda la shell.
- No se admiten negaciones (`!`), rutas absolutas, componentes `..` ni la sintaxis completa de gitignore. Las reglas inválidas impiden el arranque.

**Las exclusiones se aplican mediante montajes de protección**, no mediante instrucciones a Pi. Las rutas permitidas siguen escribiéndose directamente en el host. Los archivos coincidentes se cubren con sustitutos sin contenido accesible y los árboles de directorios, con sustitutos inaccesibles y de solo lectura. Los nombres pueden seguir apareciendo en los listados, pero el contenido original no puede leerse ni escribirse. También se protegen los alias por hardlink dentro del proyecto, incluidos los de archivos situados en directorios excluidos.

Comportamiento importante:

- Las coincidencias se calculan **al arrancar**, no continuamente. Los patrones sin coincidencias no reservan rutas futuras. No añadas ni muevas secretos, ni reorganices el árbol desde el host, mientras se ejecuta el sandbox; reinícialo para recalcular la protección. Las copias, backups, copias renombradas y el historial de Git no quedan protegidos automáticamente.
- No se siguen symlinks al buscar coincidencias. Una regla que excluye un symlink o puede atravesarlo impide el arranque; excluye su destino real o su directorio padre. Los patrones recursivos pueden rechazar symlinks de forma conservadora.
- Las rutas protegidas son puntos de montaje y no pueden borrarse ni reemplazarse desde el sandbox; tampoco pueden eliminarse los directorios que las contienen. Los archivos permitidos mantienen su comportamiento normal de guardado.
- Se recorre el árbol, incluidos los directorios excluidos, para detectar alias por hardlink. Un árbol sin permisos de lectura impide el arranque y los árboles grandes pueden tardar más. Con exclusiones activas, los nombres de las entradas deben ser UTF-8; la ruta raíz del proyecto sí admite bytes no UTF-8.
- Cambiar las reglas selecciona un estado separado para no exponer historiales que puedan contener datos ahora excluidos. Sin un perfil de autenticación compartido, ese conjunto de reglas requiere su propio login. Restaurar reglas anteriores reutiliza su estado correspondiente. Las exclusiones no borran datos del host ni revocan credenciales.

### Estado y credenciales

No se copian al sandbox `~/.pi`, sesiones, extensiones, skills, tokens ni claves del host. Sin un perfil compartido, el estado persistente se aísla por **ruta absoluta del proyecto y reglas de exclusión**:

```text
~/.local/state/pi-sandbox/<sha256-de-la-identidad>/home/
```

Este directorio aparece como `/home/sandbox`; Pi usa `~/.pi/agent`. Las ejecuciones con la misma identidad comparten estado; los proyectos distintos no. Mover un proyecto cambia su identidad.

Para reiniciar el estado, elimina su directorio **desde el host y con todas las sesiones asociadas detenidas**. `--state-root` permite cambiar la ubicación de almacenamiento; no puede estar dentro del proyecto ni contenerlo.

Para pasar una API key explícitamente sin incluirla en los argumentos (Bash):

```bash
read -rs -p 'API key: ' OPENAI_API_KEY; echo
export OPENAI_API_KEY
pi-sandbox --project /ruta/al/proyecto --network --env OPENAI_API_KEY
unset OPENAI_API_KEY
```

**Las variables pasadas y las credenciales guardadas dentro del sandbox son accesibles para los agentes.** El launcher protege el host; no oculta a Pi sus propias credenciales. Utiliza credenciales dedicadas y limitadas. Trata `--env NOMBRE` como una concesión explícita y evita pasar configuración sensible indiscriminadamente.

## Modelo de aislamiento

| Recurso | Acceso |
| --- | --- |
| Proyecto seleccionado | Lectura y escritura, salvo rutas excluidas |
| Directorio personal privado del proyecto y perfil | Lectura y escritura persistente |
| Credenciales compartidas | Solo con `--auth-profile NOMBRE` explícito |
| `/tmp` y `/run` privados | Efímeros |
| `/usr`, rutas de compatibilidad `/bin`/`lib`, instalación de Pi | Solo lectura |
| Certificados del sistema y configuración mínima | Solo lectura |
| HOME real, otros proyectos, `/etc` completo, `/sys` | No montados |
| Agente SSH, D-Bus, Wayland/X11 y socket Docker del host | No montados por el launcher |
| Entorno del host y descriptores adicionales | No heredados, salvo variables explícitas |
| Procesos del host | Ocultos mediante un namespace PID y `/proc` privado |
| Red | Deshabilitada por defecto; `--network` comparte la del host |

Se eliminan capabilities, se deshabilitan los namespaces de usuario anidados, se separa la sesión de terminal y el sandbox termina si desaparece su proceso padre. No hay alternativa de ejecución sin aislamiento. `PI_OFFLINE` solo reduce la actividad automática de Pi; el aislamiento real de red procede del namespace de red.

Cuando stdin y stdout son terminales, un pseudoterminal (PTY) dedicado transmite la entrada/salida y los cambios de tamaño sin compartir la terminal de control de la shell del host. Al salir se restaura el modo de terminal y se devuelve el código de salida del proceso (`128 + señal` si termina por una señal). Con pipes o redirecciones, la ejecución es directa, sin PTY añadido ni mezcla adicional de stdout/stderr.

### Límites de seguridad

- **`--network` no es una lista de proveedores permitidos.** Permite Internet, LAN, localhost y sockets Unix abstractos del namespace de red del host. Un agente puede exfiltrar datos visibles o acceder a servicios locales sin autenticación. Configurar `HTTP_PROXY` no obliga por sí solo a usarlo.
- Los proveedores remotos necesitan red. El modo sin red sirve para inspecciones locales y pruebas.
- Los agentes pueden modificar o borrar todas las rutas no excluidas, incluido `.git`. Utiliza backups, commits o worktrees desechables. Los archivos ocultos, `.env`, claves y backups son visibles salvo que se excluyan.
- Selecciona un directorio de proyecto acotado. Evita sockets del host, hardlinks a archivos externos y submontajes sensibles: un bind mount no sanea su contenido. Los symlinks a rutas externas no montadas no permiten escapar, pero los hardlinks ya apuntan al mismo archivo.
- Se comparten el kernel y los binarios del sistema. No es una máquina virtual; no hay perfil seccomp adicional ni cuotas de CPU, memoria o disco. Los procesos hostiles pueden agotar recursos o explotar vulnerabilidades del kernel.
- La salida de terminal no filtra secuencias de escape, operaciones de portapapeles OSC ni contenido malicioso. En modo interactivo, stdout y stderr comparten el PTY.
- La configuración del proyecto, las extensiones y el estado privado pueden ejecutar código dentro del sandbox y persistir entre sesiones. Revisa los scripts generados y el estado antes de ejecutarlos fuera de él.

### Mantener el launcher fuera de los proyectos expuestos

Un agente que trabaje sobre este repositorio puede modificar su código, scripts, pruebas y binarios generados. Compilar o ejecutar una copia modificada en el host puede comprometerlo. Instala un binario revisado fuera de los proyectos expuestos a agentes y no reutilices un launcher modificable por un agente sin revisarlo:

```sh
install -Dm755 target/release/pi-sandbox "$HOME/.local/bin/pi-sandbox"
cd /ruta/al/proyecto
pi-sandbox --network
```

## Compilación desde el código fuente

La compilación requiere Rust/Cargo 1.85+ y un linker C. Las dependencias Rust están fijadas en `Cargo.lock` y se incorporan al binario; no se descargan al ejecutarlo. Los equipos de destino no necesitan Rust ni Python.

```sh
cargo build --release --locked
./target/release/pi-sandbox --help
install -Dm755 target/release/pi-sandbox "$HOME/.local/bin/pi-sandbox"
```

La compilación normal usa la libc del equipo compilador. Para crear un paquete estático musl con una toolchain gestionada por rustup:

```sh
rustup target add x86_64-unknown-linux-musl
./scripts/build-release.sh
```

El script genera:

```text
dist/pi-sandbox-x86_64-unknown-linux-musl/pi-sandbox
dist/pi-sandbox-x86_64-unknown-linux-musl.tar.gz
dist/pi-sandbox-x86_64-unknown-linux-musl.tar.gz.sha256
```

En equipos ARM64, el target predeterminado es `aarch64-unknown-linux-musl`. Puedes cambiarlo mediante `TARGET`; la compilación cruzada también requiere el linker y el target adecuados. Los binarios son específicos de Linux y su arquitectura. **Bubblewrap, Pi y las herramientas del sistema siguen siendo dependencias externas**, aunque el launcher sea estático.

Para verificar y extraer un paquete:

```sh
sha256sum -c pi-sandbox-x86_64-unknown-linux-musl.tar.gz.sha256
tar -xzf pi-sandbox-x86_64-unknown-linux-musl.tar.gz
./pi-sandbox-x86_64-unknown-linux-musl/pi-sandbox --help
```

Detén las sesiones antes de sustituir binarios manualmente; no extraigas un paquete sobre un ejecutable en uso.

### Releases de GitHub

[El workflow de publicación](.github/workflows/release.yml) se ejecuta al subir tags y publica un ejecutable estático para Linux x86_64, su checksum SHA-256 y un tarball con su checksum. Comprueba formato, Clippy, pruebas unitarias, pruebas offline del instalador, enlace estático, arranque básico, diagnóstico de dependencias ausentes y checksums. Las pruebas de integración completas requieren un host con Pi y namespaces de usuario operativos.

Para usar el ejecutable suelto de una release:

```sh
sha256sum -c pi-sandbox-linux-x86_64.sha256
chmod +x pi-sandbox-linux-x86_64
./pi-sandbox-linux-x86_64 --check
```

## Pruebas

```sh
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked

# Ejecutar las pruebas de integración contra el binario estático distribuible
PI_SANDBOX_TEST_BIN="$PWD/dist/pi-sandbox-x86_64-unknown-linux-musl/pi-sandbox" \
  cargo test --locked --tests
```

Las pruebas están escritas en Rust y usan shells del sistema para las sondas. No necesitan Python, credenciales ni llamadas a proveedores. Las pruebas de integración requieren Linux, Bubblewrap operativo y Pi autónomo; los fallos de aislamiento no se omiten silenciosamente.

Se comprueban la escritura en el proyecto, la persistencia y separación del directorio personal, los enlaces externos, la limpieza del entorno y los descriptores, el aislamiento de procesos, los montajes de solo lectura, la red bloqueada y explícita, las restricciones de namespaces anidados, el comportamiento de terminal, los códigos de salida y el arranque real de Pi. También se cubren las reglas de exclusión y los alias, la separación y compatibilidad del estado, los perfiles compartidos y bloqueos de credenciales, y la ausencia de ejecución alternativa si falla Bubblewrap.
