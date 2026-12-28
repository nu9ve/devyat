# Contribuir

Se aceptan contribuciones: arreglos, pruebas y documentos. Antes de empezar, lee el [README](README.es.md), [cómo se compila](docs/desarrollo.md) y [AGENTS](AGENTS.md).

## Licencia de lo que aportas

Lo que aportas entra bajo la misma licencia que el resto del repo: **MIT o Apache-2.0, a elección de quien lo use** ([LICENSE-MIT](LICENSE-MIT), [LICENSE-APACHE](LICENSE-APACHE)). No hay CLA.

## Developer Certificate of Origin (DCO)

Cada commit lleva una línea `Signed-off-by` con tu nombre y tu correo. Con ella certificas el [Developer Certificate of Origin 1.1](https://developercertificate.org/): que tienes derecho a aportar ese cambio bajo la licencia del repo. Git la agrega solo:

```bash
git commit -s
```

Un commit sin esa línea no se integra. Para firmar commits que ya hiciste: `git rebase --signoff main`.

## Cómo

1. Una falla de seguridad no va en un issue: [cómo avisar](SECURITY.md).
2. Abre un issue antes de un cambio grande, para acordar el enfoque.
3. Corre el gate antes de mandar el cambio: `zsh scripts/check.sh` (copia fijada de `nu9ve/core` y las pruebas de Swift de `apps/mac`). No hay CI automático.
4. La copia `vendor/nu9ve-core/` no se edita: un arreglo ahí va a `nu9ve/core`, y aquí se vuelve a fijar en un cambio propio.
5. Un pull request por cambio, con un mensaje que diga qué cambia y si rompe algo.

Los documentos están en español; el README está también en inglés, y los dos se cambian juntos.
