use std::ffi::{c_void, CStr};
use std::ptr::NonNull;
use ash::vk;
use raw_window_handle::{
    AndroidDisplayHandle, AndroidNdkWindowHandle, DisplayHandle, HandleError, HasDisplayHandle,
    HasWindowHandle, RawDisplayHandle, RawWindowHandle, WindowHandle,
};

struct AndroidNativeWindowTarget {
    window_ptr: NonNull<c_void>,
}

impl HasDisplayHandle for AndroidNativeWindowTarget {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        Ok(unsafe { DisplayHandle::borrow_raw(RawDisplayHandle::Android(AndroidDisplayHandle::new())) })
    }
}

impl HasWindowHandle for AndroidNativeWindowTarget {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let ndk_handle = AndroidNdkWindowHandle::new(self.window_ptr);
        Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::AndroidNdk(ndk_handle)) })
    }
}

#[derive(Debug, Clone)]
pub struct VulkanDeviceInfo {
    pub gpu_name: String,
    pub vk_api_version: u32,
    pub supports_f16: bool,
}

pub struct VulkanHybridContext {
    pub instance: wgpu::Instance,
    pub surface: wgpu::Surface<'static>,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub surface_config: wgpu::SurfaceConfiguration,
    pub info: VulkanDeviceInfo,
}

impl VulkanHybridContext {
    /// Cria o contexto híbrido `wgpu` + `ash` a partir de um ponteiro `ANativeWindow` válido.
    ///
    /// # Safety
    /// `native_window_ptr` deve apontar para um `ANativeWindow` válido durante toda a vida útil da `Surface`.
    pub async unsafe fn new_from_native_window(
        native_window_ptr: *mut c_void,
        width: u32,
        height: u32,
    ) -> Result<Self, String> {
        let non_null = NonNull::new(native_window_ptr)
            .ok_or_else(|| "Ponteiro ANativeWindow nulo".to_string())?;

        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::VULKAN,
            flags: wgpu::InstanceFlags::default(),
            backend_options: wgpu::BackendOptions::default(),
        });

        let target = AndroidNativeWindowTarget {
            window_ptr: non_null,
        };

        let surface = instance
            .create_surface_unsafe(wgpu::SurfaceTargetUnsafe::RawHandle {
                raw_display_handle: target.display_handle().map_err(|e| e.to_string())?.as_raw(),
                raw_window_handle: target.window_handle().map_err(|e| e.to_string())?.as_raw(),
            })
            .map_err(|e| format!("Falha ao criar wgpu::Surface em ANativeWindow: {e}"))?;

        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
            })
            .await
            .ok_or_else(|| "Nenhum adaptador Vulkan compatível encontrado".to_string())?;

        let adapter_features = adapter.features();
        let supports_f16 = adapter_features.contains(wgpu::Features::SHADER_F16);

        let mut required_features = wgpu::Features::empty();
        if supports_f16 {
            required_features |= wgpu::Features::SHADER_F16;
        }

        let (gpu_name, vk_api_version) = adapter.as_hal::<wgpu::hal::api::Vulkan, _, _>(|hal_adapter| {
            match hal_adapter {
                Some(a) => {
                    let raw_instance: &ash::Instance = a.shared_instance().raw_instance();
                    let phys_dev: vk::PhysicalDevice = a.raw_physical_device();
                    let props = raw_instance.get_physical_device_properties(phys_dev);
                    let name = CStr::from_ptr(props.device_name.as_ptr())
                        .to_string_lossy()
                        .into_owned();
                    (name, props.api_version)
                }
                None => ("Vulkan-Unknown".to_string(), 0),
            }
        });

        let (device, queue) = adapter
            .request_device(
                &wgpu::DeviceDescriptor {
                    label: Some("THZ-RayViewer Hybrid Device"),
                    required_features,
                    required_limits: wgpu::Limits::default()
                        .using_resolution(adapter.limits()),
                    memory_hints: wgpu::MemoryHints::Performance,
                },
                None,
            )
            .await
            .map_err(|e| format!("Falha ao requisitar wgpu::Device: {e}"))?;

        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| !f.is_srgb())
            .unwrap_or(caps.formats[0]);

        let present_mode = if caps.present_modes.contains(&wgpu::PresentMode::Mailbox) {
            wgpu::PresentMode::Mailbox
        } else {
            wgpu::PresentMode::Fifo
        };

        let surface_config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: width.max(1),
            height: height.max(1),
            present_mode,
            alpha_mode: caps.alpha_modes.first().copied().unwrap_or(wgpu::CompositeAlphaMode::Auto),
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };

        surface.configure(&device, &surface_config);

        Ok(Self {
            instance,
            surface,
            adapter,
            device,
            queue,
            surface_config,
            info: VulkanDeviceInfo {
                gpu_name,
                vk_api_version,
                supports_f16,
            },
        })
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.surface_config.width = width.max(1);
        self.surface_config.height = height.max(1);
        self.surface.configure(&self.device, &self.surface_config);
    }

    /// Executa código `ash` diretamente sobre os handles Vulkan internos do `wgpu::Device`.
    ///
    /// # Safety
    /// Qualquer mutação de estado Vulkan (`vk::Queue`, layouts de `vk::Image`) deve ser
    /// sincronizada e restaurada para o estado esperado pelo `wgpu`.
    pub unsafe fn with_raw_vulkan<F, R>(&self, f: F) -> Option<R>
    where
        F: FnOnce(&ash::Device, vk::PhysicalDevice, vk::Queue) -> R,
    {
        let phys_dev = self.adapter.as_hal::<wgpu::hal::api::Vulkan, _, _>(|a| {
            a.map(|hal_a| hal_a.raw_physical_device())
        })?;

        self.device.as_hal::<wgpu::hal::api::Vulkan, _, _>(|hal_dev| {
            hal_dev.map(|d| {
                let raw_dev: &ash::Device = d.raw_device();
                let raw_queue: vk::Queue = d.raw_queue();
                f(raw_dev, phys_dev, raw_queue)
            })
        })
    }

    /// Executa código `ash` com acesso também a `&ash::Instance` sobre os handles Vulkan internos do `wgpu`.
    ///
    /// # Safety
    /// Qualquer mutação de estado Vulkan (`vk::Queue`, layouts de `vk::Image`) deve ser
    /// sincronizada e restaurada para o estado esperado pelo `wgpu`.
    pub unsafe fn with_raw_instance_and_device<F, R>(&self, f: F) -> Option<R>
    where
        F: FnOnce(&ash::Instance, &ash::Device, vk::PhysicalDevice, vk::Queue) -> R,
    {
        self.adapter.as_hal::<wgpu::hal::api::Vulkan, _, _>(|hal_adapter| {
            let a = hal_adapter?;
            let raw_instance: &ash::Instance = a.shared_instance().raw_instance();
            let phys_dev: vk::PhysicalDevice = a.raw_physical_device();
            self.device.as_hal::<wgpu::hal::api::Vulkan, _, _>(|hal_dev| {
                hal_dev.map(|d| {
                    let raw_dev: &ash::Device = d.raw_device();
                    let raw_queue: vk::Queue = d.raw_queue();
                    f(raw_instance, raw_dev, phys_dev, raw_queue)
                })
            })
        })
    }
}
