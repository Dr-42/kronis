// @generated automatically by Diesel CLI.

diesel::table! {
    devices (id) {
        id -> Uuid,
        device_identifier -> Text,
        #[max_length = 100]
        device_type -> Nullable<Varchar>,
        created_at -> Timestamptz,
    }
}

diesel::table! {
    fitness_body_stats (id) {
        id -> Uuid,
        user_id -> Uuid,
        log_date -> Date,
        weight_kg -> Nullable<Numeric>,
        measurements -> Nullable<Jsonb>,
        created_at -> Timestamptz,
        updated_at -> Timestamptz,
    }
}

diesel::table! {
    food_log (id) {
        id -> Uuid,
        user_id -> Uuid,
        #[max_length = 255]
        food_name -> Varchar,
        log_time -> Timestamptz,
        calories -> Nullable<Int4>,
        protein_g -> Nullable<Numeric>,
        carbs_g -> Nullable<Numeric>,
        fat_g -> Nullable<Numeric>,
        notes -> Nullable<Text>,
        created_at -> Timestamptz,
    }
}

diesel::table! {
    journal_entries (id) {
        id -> Uuid,
        user_id -> Uuid,
        entry_text -> Nullable<Text>,
        mood_ratings -> Nullable<Jsonb>,
        media -> Nullable<Jsonb>,
        tags -> Nullable<Array<Nullable<Text>>>,
        entry_date -> Date,
        is_end_of_day_journal -> Nullable<Bool>,
        created_at -> Timestamptz,
        updated_at -> Timestamptz,
    }
}

diesel::table! {
    schedules (id) {
        id -> Uuid,
        user_id -> Uuid,
        #[max_length = 255]
        title -> Varchar,
        description -> Nullable<Text>,
        start_time -> Timestamptz,
        end_time -> Timestamptz,
        rrule -> Nullable<Text>,
        is_holiday -> Nullable<Bool>,
        created_at -> Timestamptz,
        updated_at -> Timestamptz,
    }
}

diesel::table! {
    time_categories (id) {
        id -> Uuid,
        user_id -> Uuid,
        #[max_length = 100]
        name -> Varchar,
        #[max_length = 7]
        color_hex -> Nullable<Varchar>,
        is_ratable -> Bool,
        max_rating -> Int2,
        created_at -> Timestamptz,
    }
}

diesel::table! {
    time_entries (id) {
        id -> Uuid,
        user_id -> Uuid,
        category_id -> Nullable<Uuid>,
        start_time -> Timestamptz,
        end_time -> Timestamptz,
        start_note -> Nullable<Text>,
        end_note -> Nullable<Text>,
        rating -> Nullable<Int2>,
        created_at -> Timestamptz,
        updated_at -> Timestamptz,
    }
}

diesel::table! {
    user_auth_providers (id) {
        id -> Uuid,
        user_id -> Uuid,
        #[max_length = 50]
        provider -> Varchar,
        provider_user_id -> Text,
    }
}

diesel::table! {
    user_device_links (id) {
        id -> Uuid,
        user_id -> Uuid,
        device_id -> Uuid,
        #[max_length = 100]
        custom_device_name -> Nullable<Varchar>,
        media_sync_cutoff_date -> Nullable<Date>,
        last_seen -> Timestamptz,
        created_at -> Timestamptz,
    }
}

diesel::table! {
    users (id) {
        id -> Uuid,
        #[max_length = 255]
        email -> Varchar,
        #[max_length = 50]
        username -> Nullable<Varchar>,
        #[max_length = 100]
        full_name -> Nullable<Varchar>,
        avatar_url -> Nullable<Text>,
        created_at -> Timestamptz,
        updated_at -> Timestamptz,
    }
}

diesel::joinable!(fitness_body_stats -> users (user_id));
diesel::joinable!(food_log -> users (user_id));
diesel::joinable!(journal_entries -> users (user_id));
diesel::joinable!(schedules -> users (user_id));
diesel::joinable!(time_categories -> users (user_id));
diesel::joinable!(time_entries -> time_categories (category_id));
diesel::joinable!(time_entries -> users (user_id));
diesel::joinable!(user_auth_providers -> users (user_id));
diesel::joinable!(user_device_links -> devices (device_id));
diesel::joinable!(user_device_links -> users (user_id));

diesel::allow_tables_to_appear_in_same_query!(
    devices,
    fitness_body_stats,
    food_log,
    journal_entries,
    schedules,
    time_categories,
    time_entries,
    user_auth_providers,
    user_device_links,
    users,
);
