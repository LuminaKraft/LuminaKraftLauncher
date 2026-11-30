-- =============================================================================
-- Proteger las columnas de privilegios de `users`
--
-- PROBLEMA: el launcher hace `update users set ... where id = <yo>` directamente
-- desde el cliente (src/services/supabaseClient.ts:100). Si la RLS permite a un
-- usuario actualizar su propia fila sin limitar columnas, puede ponerse
-- `role = 'admin'`, `has_partner_role = true`, `partner_id = <otro partner>`.
--
-- ARREGLO: un trigger que rechaza esos cambios cuando vienen de un usuario normal
-- (rol `authenticated`). Las edge functions con service_role y el SQL Editor
-- siguen pudiendo cambiarlos.
--
-- NO ROMPE los flujos actuales del launcher, que solo:
--   - cambian display_name, avatar_url, minecraft_username(_history), updated_at
--   - vinculan Discord (discord_id, discord_username, discord_avatar, email...)
--   - desvinculan Discord (ponen a null/false los campos de Discord y partner)
--   - sincronizan Microsoft (microsoft_id, minecraft_uuid, is_minecraft_verified)
--
-- APLICAR PRIMERO EN UNA BRANCH DE SUPABASE (ver CLAUDE.md), probar login,
-- vincular/desvincular Discord y Microsoft, y luego en producción.
-- =============================================================================

create or replace function public.protect_user_privileged_columns()
returns trigger
language plpgsql
security definer
set search_path = public
as $$
begin
  -- Solo restringimos a usuarios normales; service_role (edge functions) y el
  -- SQL Editor (sin JWT) pasan sin cambios.
  if coalesce(auth.role(), '') <> 'authenticated' then
    return new;
  end if;

  -- Nunca editables por el propio usuario
  if new.id          is distinct from old.id
  or new.role        is distinct from old.role
  or new.is_active   is distinct from old.is_active
  or new.is_verified is distinct from old.is_verified
  or new.created_at  is distinct from old.created_at then
    raise exception 'No puedes modificar campos protegidos de tu cuenta'
      using errcode = '42501';
  end if;

  -- Datos que solo puede rellenar la sincronización de Discord (service_role).
  -- El usuario sí puede LIMPIARLOS (desvincular Discord), nunca darse valores.
  if (new.has_partner_role  is distinct from old.has_partner_role  and new.has_partner_role)
  or (new.partner_id        is distinct from old.partner_id        and new.partner_id is not null)
  or (new.is_discord_member is distinct from old.is_discord_member and new.is_discord_member)
  or (new.discord_roles     is distinct from old.discord_roles     and new.discord_roles is not null)
  or (new.discord_member_since is distinct from old.discord_member_since and new.discord_member_since is not null)
  or (new.last_discord_sync is distinct from old.last_discord_sync and new.last_discord_sync is not null) then
    raise exception 'Los roles de Discord solo los asigna la sincronización del servidor'
      using errcode = '42501';
  end if;

  return new;
end;
$$;

drop trigger if exists protect_user_privileged_columns on public.users;
create trigger protect_user_privileged_columns
  before update on public.users
  for each row
  execute function public.protect_user_privileged_columns();

-- Que un usuario no pueda crearse la fila ya con privilegios (si la RLS permite INSERT)
create or replace function public.protect_user_privileged_insert()
returns trigger
language plpgsql
security definer
set search_path = public
as $$
begin
  if coalesce(auth.role(), '') = 'authenticated' then
    new.role := 'user';
    new.has_partner_role := false;
    new.partner_id := null;
    new.is_discord_member := false;
    new.discord_roles := null;
  end if;
  return new;
end;
$$;

drop trigger if exists protect_user_privileged_insert on public.users;
create trigger protect_user_privileged_insert
  before insert on public.users
  for each row
  execute function public.protect_user_privileged_insert();

-- -----------------------------------------------------------------------------
-- PRUEBA (en la branch): como usuario normal esto debe FALLAR con 42501
--   update users set role = 'admin' where id = auth.uid();
--   update users set has_partner_role = true where id = auth.uid();
-- y esto debe FUNCIONAR:
--   update users set display_name = 'Test' where id = auth.uid();
--   update users set has_partner_role = false, partner_id = null where id = auth.uid();
-- -----------------------------------------------------------------------------
