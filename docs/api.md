# API for external tools

← [Back to README](../README.md)

Other programs can send files to Kramuri. Create a token in the settings under "External tools" (shown only once), then:

```sh
# check the connection
curl -H "Authorization: Bearer $TOKEN" http://localhost:8080/api/v1/ping

# import files
curl -H "Authorization: Bearer $TOKEN" \
  -F app=mytool -F external_id=project-42 -F name="Star" \
  -F tags=cutter -F files=@star.3mf -F cover=@preview.png \
  http://localhost:8080/api/v1/import
# → {"design_id": 17, "created": true, "url": "/designs/17"}
```

- `app` (`[a-z0-9_-]`, max. 32) and `external_id` (max. 128 characters) identify the project in the tool. Sending again replaces the previously imported files in the same design; own changes in Kramuri (title, cover, tags, additional files) are kept.
- `files` (repeatable, required), optionally `name`, `description` (only if still empty), `tags` (repeatable) and `cover` (PNG/JPEG/WebP).
- A token is valid only for `/api/v1` and is required even without a password. CORS is open for `/api/v1` so browser apps (also via `file://`) can send.
- Errors: `401` wrong or revoked token, `409` upload folder not reachable, `413` too large (`KRAMURI_UPLOAD_MAX_SIZE`).

[shapesmith](https://github.com/nyrosmith/shapesmith) uses this API ("An Kramuri senden").
