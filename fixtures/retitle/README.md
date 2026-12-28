# Fixtures de retitle · 2026-10-28

`stalker-v3.json` fue generado por `SessionManifest` de Stalker 0.5 con UUIDs
sintéticos, origen civil/epoch y un campo desconocido con Int64.max. No contiene
media personal. Las pruebas crean archivos de bytes centinela temporales para
comprobar preservación exacta; **no son videos/audio reproducibles**. Los tests
existentes de StalkerCapture generan el media/PCM/ALAC real sintético por separado.

`stalker-retitle.schema.json` fija el schema del handoff nüün
`stalker-coordinated-retitle/1`, leído el 28 de octubre de 2026 desde
`n-creator-utils/docs/contracts/stalker-retitle.schema.json`.
SHA-256: `8e1581f2e2e9d6c0bb6bad74d7133eb427911a64c30a1ecb2d29c677ca24ff18`.
El puente valida request, capabilities y resultado con esa copia fijada.

Swift cubre manifests v1/v2 construidos sin campos nuevos, más v3 con campos
opcionales y rechazo de major desconocido. El fixture mínimo anterior de nüün
sólo satisface su lectura parcial: aquí se usa el manifest completo del productor
para validar con Stalker real, sin reinterpretar el schema del archivador.

Ejecutar `zsh scripts/check.sh` y `python3 scripts/test-retitle-bridge.py` desde la raíz.
El protocolo es de nüün: [stalker-retitle-v1](https://github.com/nu9ve/n-creator-utils/blob/master/docs/contracts/stalker-retitle-v1.md).
`scripts/test-contract-closure.py` prueba el recorrido completo con las tres apps.
