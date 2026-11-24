# Facturador web (SvelteKit)

Versión web del cliente de escritorio (`../desktop`): misma funcionalidad, reglas y textos, como aplicación de una sola página en SvelteKit 3 + Svelte 5 y TypeScript.

```bash
pnpm install
pnpm dev       # http://localhost:8081, reenvía /api a http://localhost:8080
pnpm test      # Vitest
pnpm check     # svelte-check + TypeScript
pnpm build     # estático en build/ (200.html es la página de respaldo)
```

- `FACTURAS_API_URL=http://host:puerto pnpm dev` cambia el backend al que reenvía el servidor de desarrollo.
- `VITE_API_URL=https://api.ejemplo.com pnpm build` compila contra otro origen (el backend debe permitirlo en `CORS_ALLOWED_ORIGINS`); por defecto usa `/api/v1` en el mismo origen.
- En Docker (`docker compose up -d --build` desde la raíz) se compila con Node y se sirve con nginx en el puerto `8081`; nginx reenvía `/api/` al servicio `backend`.

Estructura de `src/lib/`: `domain/`, `application/` e `infrastructure/` (TypeScript sin framework), `i18n/` (textos en español e inglés), `ui/` (estado de la aplicación en `app.svelte.ts`, componentes y vistas). Las rutas están en `src/routes/`.
