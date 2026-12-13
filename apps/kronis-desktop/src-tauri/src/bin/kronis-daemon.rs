fn main() {
    let data_dir = kronis_desktop_lib::theme::resolve_linux_data_dir()
        .expect("failed resolving Linux XDG data dir for kronis-daemon");

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("failed creating tokio runtime");

    rt.block_on(async move {
        let core = kronis_desktop_lib::init_shared_core(data_dir)
            .expect("failed initializing Kronis core");
        kronis_desktop_lib::ensure_inprocess_services(&core);
        eprintln!(
            "kronis-daemon active (data={}, node={})",
            core.data_dir.display(),
            core.node_id
        );
        let _ = tokio::signal::ctrl_c().await;
    });
}
