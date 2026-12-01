-- =============================================================================
-- Revisión de seguridad de Supabase (SOLO LECTURA: no cambia nada)
-- Pégalo en Supabase Dashboard → SQL Editor → Run, y guarda los resultados.
-- =============================================================================

-- 1. ¿Qué tablas tienen RLS activada? (rowsecurity = false → cualquiera con la anon key
--    puede leer/escribir según los GRANT, sin políticas)
select tablename, rowsecurity
from pg_tables
where schemaname = 'public'
order by tablename;

-- 2. Todas las políticas RLS del esquema public
--    Fíjate sobre todo en las de UPDATE/ALL de `users`, `modpacks`, `modpack_versions`.
select tablename, policyname, cmd, roles, qual as using_expr, with_check
from pg_policies
where schemaname = 'public'
order by tablename, cmd, policyname;

-- 3. Columnas de `users` que los roles del cliente pueden actualizar.
--    Si aparecen `role`, `has_partner_role`, `partner_id`, `is_verified`... con
--    `authenticated`, cualquier usuario puede darse esos permisos a sí mismo.
select grantee, privilege_type, column_name
from information_schema.column_privileges
where table_schema = 'public'
  and table_name = 'users'
  and grantee in ('anon', 'authenticated')
  and privilege_type in ('UPDATE', 'INSERT')
order by grantee, privilege_type, column_name;

-- 4. Triggers existentes en `users` (para no duplicar protecciones)
select tgname, pg_get_triggerdef(t.oid) as definition
from pg_trigger t
join pg_class c on c.oid = t.tgrelid
join pg_namespace n on n.oid = c.relnamespace
where n.nspname = 'public' and c.relname = 'users' and not t.tgisinternal;

-- 5. ¿Ve un visitante anónimo las URLs de descarga de los ZIP?
--    Si la política SELECT de modpack_versions deja a `anon` leer file_url,
--    cualquiera puede descargar todos los ZIP sin el launcher ni cuenta.
select policyname, cmd, roles, qual
from pg_policies
where schemaname = 'public' and tablename in ('modpack_versions', 'modpacks')
  and cmd in ('SELECT', 'ALL');

-- 6. ¿Hay modpacks inactivos/borradores cuya URL de ZIP siga siendo pública?
select m.id, m.is_active, count(v.*) as versions_with_url
from public.modpacks m
join public.modpack_versions v on v.modpack_id = m.id
where v.file_url is not null
group by m.id, m.is_active
order by m.is_active;
