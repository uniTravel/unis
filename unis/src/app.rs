//! # **unis** 应用上下文
#![allow(unused_imports)]

mod name;

pub(crate) use name::NAME;

pub use name::Name;

use ahash::{AHashSet, RandomState};
use rkyv::{
    Archive, Deserialize,
    de::Pool,
    rancor::{Error, Strategy},
};
use std::{
    any::TypeId,
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};
use tokio::{
    sync::{Notify, OnceCell, mpsc, watch},
    task::JoinSet,
};
use tokio_util::{sync::CancellationToken, task::TaskTracker};
use tracing::{debug, error, info, warn};
use uuid::Uuid;

use crate::domain::{Aggregate, CommandEnum};

static APP: LazyLock<App> = LazyLock::new(|| {
    let app_tasks = TaskTracker::new();
    let (init_tx, init_rx) = mpsc::unbounded_channel::<Init>();
    let (gate_tx, gate_rx) = watch::channel(Gate::Pending);
    app_tasks.spawn(init(app_tasks.clone(), init_rx, gate_tx));
    App::new(app_tasks, init_tx, gate_rx)
});
static TYPES: LazyLock<Mutex<AHashSet<&str>>> = LazyLock::new(|| Mutex::new(AHashSet::new()));

/// 应用
pub fn app() -> &'static App {
    &APP
}

/// 启动闸门枚举
#[derive(Clone, Copy, PartialEq)]
pub enum Gate {
    /// 挂起
    Pending,
    /// 放行
    Release,
    /// 取消
    Cancel,
}

/// 初始化报告枚举
pub enum Init {
    /// 初始化
    Initial,
    /// 完成初始化
    Initialized,
    /// 启动应用任务
    Launch(&'static str),
    /// 启动应用任务成功
    Success,
    /// 启动失败
    Fail,
}

async fn init(
    app_tasks: TaskTracker,
    mut init_rx: mpsc::UnboundedReceiver<Init>,
    gate_tx: watch::Sender<Gate>,
) {
    let mut initialized = false;
    let mut count = 0;
    let mut fail = false;
    let mut aggs = AHashSet::new();
    loop {
        match init_rx.recv().await {
            Some(rpt) => {
                match rpt {
                    Init::Initial => {
                        count += 1;
                    }
                    Init::Initialized => {
                        initialized = true;
                    }
                    Init::Launch(name) => {
                        if !aggs.insert(name) {
                            count += 1;
                        }
                    }
                    Init::Success => {
                        count -= 1;
                    }
                    Init::Fail => {
                        count -= 1;
                        fail = true;
                    }
                }
                if initialized && count == 0 {
                    if fail {
                        if let Err(_) = gate_tx.send(Gate::Cancel) {
                            debug!("启动闸门通道接收端已全部关闭");
                        }
                        app_tasks.close();
                        return;
                    } else {
                        if let Err(_) = gate_tx.send(Gate::Release) {
                            debug!("启动闸门通道接收端已全部关闭");
                        }
                        return;
                    }
                }
            }
            None => {
                debug!("初始化通道发送端已全部关闭");
                break;
            }
        }
    }
}

/// 应用结构
pub struct App {
    init_tasks: TaskTracker,
    app_tasks: TaskTracker,
    root: CancellationToken,
    init_tx: mpsc::UnboundedSender<Init>,
    gate_rx: watch::Receiver<Gate>,
    shut: AtomicBool,
}

impl App {
    fn new(
        app_tasks: TaskTracker,
        init_tx: mpsc::UnboundedSender<Init>,
        gate_rx: watch::Receiver<Gate>,
    ) -> Self {
        Self {
            init_tasks: TaskTracker::new(),
            app_tasks,
            root: CancellationToken::new(),
            init_tx,
            gate_rx,
            shut: AtomicBool::new(false),
        }
    }

    /// 获取取消凭据
    pub fn cancellation(&'static self) -> CancellationToken {
        self.root.clone()
    }

    /// 获取启动闸门
    pub fn gate(&'static self) -> watch::Receiver<Gate> {
        self.gate_rx.clone()
    }

    /// 检查应用是否就绪
    pub fn ready(&'static self) -> bool {
        *self.gate_rx.borrow() == Gate::Release
    }

    /// 发送初始化报告
    pub fn send(&self, message: Init) {
        if *self.gate_rx.borrow() == Gate::Pending {
            if let Err(_) = self.init_tx.send(message) {
                debug!("初始化通道接收端已关闭");
            }
        }
    }

    /// 初始化特定聚合类型的订阅者
    #[cfg(feature = "subscriber")]
    pub fn subscriber<C, S>(&'static self)
    where
        C: CommandEnum + Sync,
        <C as Archive>::Archived: Deserialize<C, Strategy<Pool, Error>>,
        <C::E as Archive>::Archived: rkyv::Deserialize<C::E, Strategy<Pool, Error>>,
        S: crate::subscriber::Subscriber<C::A, C, C::E>,
    {
        let agg_type = std::any::type_name::<C::A>();
        info!(agg_type, "初始化订阅者");
        let mut types = TYPES.lock().unwrap();
        if types.insert(agg_type) {
            let handle = self.init_tasks.spawn(S::launch(self));
            self.init_tasks.spawn(async move {
                if let Err(e) = handle.await {
                    error!(agg_type, "初始化订阅者错误：{e}");
                    self.send(Init::Fail);
                }
            });
            self.send(Init::Initial);
        } else {
            warn!(agg_type, "重复初始化订阅者");
        }
    }

    /// 初始化特定聚合类型的发送者
    #[cfg(feature = "sender")]
    pub fn sender<C, S>(&'static self, sender: &'static OnceCell<S>)
    where
        C: CommandEnum + Sync,
        <C as Archive>::Archived: Deserialize<C, Strategy<Pool, Error>>,
        <C::E as Archive>::Archived: rkyv::Deserialize<C::E, Strategy<Pool, Error>>,
        S: crate::sender::Sender<C::A, C, C::E>,
    {
        let agg_type = std::any::type_name::<C::A>();
        info!(agg_type, "初始化发送者");
        let mut types = TYPES.lock().unwrap();
        if types.insert(agg_type) {
            let handle = self
                .init_tasks
                .spawn(async move { sender.get_or_init(|| S::new(self)).await });
            self.init_tasks.spawn(async move {
                if let Err(e) = handle.await {
                    error!(agg_type, "初始化发送者错误：{e}");
                    self.send(Init::Fail);
                }
            });
            self.send(Init::Initial);
        } else {
            warn!(agg_type, "重复初始化发送者");
        }
    }

    /// 启用异步任务
    pub fn spawn<Fut>(&'static self, task: Fut)
    where
        Fut: Future<Output = ()> + Send + 'static,
    {
        self.app_tasks.spawn(task);
    }

    fn shutdown(&self) {
        if self.shut.swap(true, Ordering::Relaxed) {
            warn!("重复关闭应用");
            return;
        }
        info!("开始优雅退出");
        self.root.cancel();
        self.app_tasks.close();
    }

    /// 等待所有后台任务优雅退出
    pub async fn all_done(&'static self) {
        let _ = tokio::spawn(async {
            shutdown_signal().await;
            self.shutdown();
        });
        info!("开始监听关闭信号");
        self.init_tasks.close();
        info!("等待应用完成初始化...");
        self.init_tasks.wait().await;
        info!("应用完成初始化");
        self.send(Init::Initialized);

        self.app_tasks.wait().await;
        info!("优雅退出所有后台任务");
    }

    #[doc(hidden)]
    #[cfg(any(test, feature = "test-utils"))]
    pub async fn setup(&'static self) {
        self.init_tasks.close();
        info!("等待应用完成初始化...");
        self.init_tasks.wait().await;
        info!("应用完成初始化");
        self.send(Init::Initialized);
    }

    #[doc(hidden)]
    #[cfg(any(test, feature = "test-utils"))]
    pub async fn teardown(&'static self) {
        self.shutdown();

        self.app_tasks.wait().await;
        info!("优雅退出所有后台任务");
    }
}

async fn shutdown_signal() {
    cfg_select! {
        unix => {
            use tokio::signal::unix::{SignalKind, signal};

            let mut sigint = match signal(SignalKind::interrupt()) {
                Ok(sigint) => sigint,
                Err(e) => {
                    panic!("监听 SIGINT 信号失败：{e}");
                }
            };
            let mut sigterm = match signal(SignalKind::terminate()) {
                Ok(sigterm) => sigterm,
                Err(e) => {
                    panic!("监听 SIGTERM 信号失败：{e}");
                }
            };
            tokio::select! {
                _ = sigint.recv() => info!("收到 SIGINT 信号"),
                _ = sigterm.recv() => info!("收到 SIGTERM 信号"),
            }
        }
        _ => {
            use tracing::{error, info};

            if let Err(e) = tokio::signal::ctrl_c().await {
                error!("监听 Ctrl-C 信号失败: {e}");
                return;
            }
            info!("收到 Ctrl-C 信号");
        }
    }
}
