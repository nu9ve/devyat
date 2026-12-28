# Gesto sostenido · stalker-events/1, contrato 1.4

Fixture sintético sin contenido personal, pantalla de 1000×1000 puntos.

- 1.1–2.0 s: Ctrl primero, después Fn; termina soltando Ctrl.
- 3.1–4.0 s: Fn primero, después Ctrl derecha; termina soltando Fn.
- 5.1–5.2 s: ambas, interrumpidas por `tapDisabled` de duración cero.
- 6 s: snapshot vacío después del gap; no reactivar un estado antiguo.

La política propuesta es combinación exacta, apagada por defecto. Posiciones
constantes permiten probar un gesto sin mover el cursor después de armarlo.
El lector real de Clipper `8063927` acepta encabezado y los 14 eventos; esto
prueba compatibilidad de lectura, no render ni detección física de Fn.
Generación/captura de las transiciones: `ModifierEventTests.swift`.
