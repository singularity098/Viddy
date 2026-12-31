// The drawing in Vulkan 1.0. The library for it is looked for when it is wanted:
// the filter works without. Each picture is brought to the chip once, and stays
// there for all that is made from it.
//
// VIDDY_MOTION_GPU, for tests: "off" for none; "any" also takes one that is the
// processor in disguise, or slow, and says what draws.

#define VK_NO_PROTOTYPES
#include "gpu.h"

#include <dlfcn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <vulkan/vulkan.h>

#include <algorithm>
#include <atomic>
#include <chrono>
#include <condition_variable>
#include <mutex>
#include <string>
#include <thread>
#include <vector>

namespace {

const uint32_t SHADER[] = {
#include "draw.inc"
};

// So many pictures under way at once, and kept: two for each, though those that
// follow each other share them.
const int DRAWS = 3;
const int KEPT = 6;
// A chip that takes longer for a picture has stopped.
const uint64_t PATIENCE = 2'000'000'000;

using Clock = std::chrono::steady_clock;
double since(Clock::time_point t) {
    return std::chrono::duration<double>(Clock::now() - t).count();
}

bool asked_for(const char* what) {
    const char* v = getenv("VIDDY_MOTION_GPU");
    return v && !strcmp(v, what);
}

#define FUNCTIONS(F)                                                                        \
    F(GetDeviceQueue) F(CreateShaderModule) F(DestroyShaderModule)                          \
    F(CreateDescriptorSetLayout) F(CreatePipelineLayout) F(CreateComputePipelines)          \
    F(CreateBuffer) F(DestroyBuffer) F(GetBufferMemoryRequirements) F(AllocateMemory)       \
    F(FreeMemory) F(BindBufferMemory) F(MapMemory) F(FlushMappedMemoryRanges)               \
    F(InvalidateMappedMemoryRanges) F(CreateDescriptorPool) F(DestroyDescriptorPool)        \
    F(AllocateDescriptorSets) F(UpdateDescriptorSets) F(CreateCommandPool)                  \
    F(DestroyCommandPool) F(AllocateCommandBuffers) F(BeginCommandBuffer)                   \
    F(EndCommandBuffer) F(CmdCopyBuffer) F(CmdPipelineBarrier) F(CmdBindPipeline)           \
    F(CmdBindDescriptorSets) F(CmdPushConstants) F(CmdDispatch) F(CreateFence)              \
    F(DestroyFence) F(ResetFences) F(WaitForFences) F(QueueSubmit)

// The chip and the program for it. There is one for all filters, for as long as
// this library is loaded: a player makes the filter anew whenever it seeks.
struct Device {
    enum State { NONE, STARTING, READY, FAILED };
    std::mutex lock;
    std::condition_variable news;
    std::atomic<State> state{NONE};

    char name[VK_MAX_PHYSICAL_DEVICE_NAME_SIZE] = "";
    VkPhysicalDeviceLimits limits{};
    VkPhysicalDeviceMemoryProperties memory{};
    VkDevice device = VK_NULL_HANDLE;
    uint32_t family = 0;
    VkQueue queue = VK_NULL_HANDLE;
    // (A queue takes from one thread at a time.)
    std::mutex submitting;
    VkDescriptorSetLayout set = VK_NULL_HANDLE;
    VkPipelineLayout layout = VK_NULL_HANDLE;
    VkPipeline pipeline = VK_NULL_HANDLE;
#define F(n) PFN_vk##n n = nullptr;
    FUNCTIONS(F)
#undef F

    static Device& get() {
        // (Never destroyed: a thread may still be at it when the program ends.)
        static Device* d = new Device;
        return *d;
    }

    void begin() {
        State none = NONE;
        if (asked_for("off") || !state.compare_exchange_strong(none, STARTING)) return;
        std::thread([this] {
            const bool ok = start();
            {
                std::lock_guard<std::mutex> l(lock);
                state = ok ? READY : FAILED;
            }
            news.notify_all();
        }).detach();
    }
    // A program should not end while a driver starts; one that hangs is left.
    void settle() {
        std::unique_lock<std::mutex> l(lock);
        news.wait_for(l, std::chrono::seconds(5), [&] { return state != STARTING; });
    }

    bool start() {
        void* lib = dlopen("libvulkan.so.1", RTLD_NOW);
        if (!lib) lib = dlopen("libvulkan.so", RTLD_NOW);
        if (!lib) return false;
        const auto find = (PFN_vkGetInstanceProcAddr)dlsym(lib, "vkGetInstanceProcAddr");
        const auto create = find ? (PFN_vkCreateInstance)find(nullptr, "vkCreateInstance") : nullptr;
        if (!create) return false;
        VkApplicationInfo app{VK_STRUCTURE_TYPE_APPLICATION_INFO};
        app.pApplicationName = "viddy_motion";
        app.apiVersion = VK_API_VERSION_1_0;
        VkInstanceCreateInfo wanted{VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO};
        wanted.pApplicationInfo = &app;
        VkInstance instance;
        if (create(&wanted, nullptr, &instance) != VK_SUCCESS) return false;
#define OF_INSTANCE(n) const auto n = (PFN_vk##n)find(instance, "vk" #n)
        OF_INSTANCE(EnumeratePhysicalDevices);
        OF_INSTANCE(GetPhysicalDeviceProperties);
        OF_INSTANCE(GetPhysicalDeviceQueueFamilyProperties);
        OF_INSTANCE(GetPhysicalDeviceMemoryProperties);
        OF_INSTANCE(CreateDevice);
        OF_INSTANCE(DestroyInstance);
        OF_INSTANCE(GetDeviceProcAddr);
#undef OF_INSTANCE

        uint32_t count = 0;
        EnumeratePhysicalDevices(instance, &count, nullptr);
        std::vector<VkPhysicalDevice> chips(count);
        EnumeratePhysicalDevices(instance, &count, chips.data());
        chips.resize(count);
        // A card of its own before one that is part of the processor.
        VkPhysicalDevice best = VK_NULL_HANDLE;
        int most = 0;
        for (VkPhysicalDevice c : chips) {
            VkPhysicalDeviceProperties p;
            GetPhysicalDeviceProperties(c, &p);
            const int worth = p.deviceType == VK_PHYSICAL_DEVICE_TYPE_DISCRETE_GPU     ? 4
                              : p.deviceType == VK_PHYSICAL_DEVICE_TYPE_INTEGRATED_GPU ? 3
                              : p.deviceType == VK_PHYSICAL_DEVICE_TYPE_VIRTUAL_GPU    ? 2
                              : asked_for("any")                                       ? 1
                                                                                       : 0;
            uint32_t families = 0;
            GetPhysicalDeviceQueueFamilyProperties(c, &families, nullptr);
            std::vector<VkQueueFamilyProperties> f(families);
            GetPhysicalDeviceQueueFamilyProperties(c, &families, f.data());
            // One that does nothing but compute leaves the player's drawing be.
            int fits = -1;
            for (uint32_t i = 0; i < families; i++) {
                if (!(f[i].queueFlags & VK_QUEUE_COMPUTE_BIT)) continue;
                if (fits < 0 || !(f[i].queueFlags & VK_QUEUE_GRAPHICS_BIT)) fits = (int)i;
            }
            if (worth <= most || fits < 0) continue;
            best = c;
            most = worth;
            family = (uint32_t)fits;
            limits = p.limits;
            memcpy(name, p.deviceName, sizeof name);
        }
        if (!best) {
            DestroyInstance(instance, nullptr);
            return false;
        }
        GetPhysicalDeviceMemoryProperties(best, &memory);

        const float first = 1;
        VkDeviceQueueCreateInfo q{VK_STRUCTURE_TYPE_DEVICE_QUEUE_CREATE_INFO};
        q.queueFamilyIndex = family;
        q.queueCount = 1;
        q.pQueuePriorities = &first;
        VkDeviceCreateInfo d{VK_STRUCTURE_TYPE_DEVICE_CREATE_INFO};
        d.queueCreateInfoCount = 1;
        d.pQueueCreateInfos = &q;
        if (CreateDevice(best, &d, nullptr, &device) != VK_SUCCESS) return false;
#define F(n)                                                  \
    n = (PFN_vk##n)GetDeviceProcAddr(device, "vk" #n);        \
    if (!n) return false;
        FUNCTIONS(F)
#undef F
        GetDeviceQueue(device, family, 0, &queue);

        VkDescriptorSetLayoutBinding buffers[4]{};
        for (uint32_t i = 0; i < 4; i++)
            buffers[i] = {i, VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, 1, VK_SHADER_STAGE_COMPUTE_BIT,
                          nullptr};
        VkDescriptorSetLayoutCreateInfo s{VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO};
        s.bindingCount = 4;
        s.pBindings = buffers;
        if (CreateDescriptorSetLayout(device, &s, nullptr, &set) != VK_SUCCESS) return false;
        const VkPushConstantRange numbers{VK_SHADER_STAGE_COMPUTE_BIT, 0, 5 * sizeof(int32_t)};
        VkPipelineLayoutCreateInfo l{VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO};
        l.setLayoutCount = 1;
        l.pSetLayouts = &set;
        l.pushConstantRangeCount = 1;
        l.pPushConstantRanges = &numbers;
        if (CreatePipelineLayout(device, &l, nullptr, &layout) != VK_SUCCESS) return false;
        VkShaderModuleCreateInfo m{VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO};
        m.codeSize = sizeof SHADER;
        m.pCode = SHADER;
        VkShaderModule shader;
        if (CreateShaderModule(device, &m, nullptr, &shader) != VK_SUCCESS) return false;
        VkComputePipelineCreateInfo p{VK_STRUCTURE_TYPE_COMPUTE_PIPELINE_CREATE_INFO};
        p.stage.sType = VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO;
        p.stage.stage = VK_SHADER_STAGE_COMPUTE_BIT;
        p.stage.module = shader;
        p.stage.pName = "main";
        p.layout = layout;
        const VkResult r =
            CreateComputePipelines(device, VK_NULL_HANDLE, 1, &p, nullptr, &pipeline);
        DestroyShaderModule(device, shader, nullptr);
        return r == VK_SUCCESS;
    }

    // The memory with all of `must`, and if there is one also `better`.
    int memory_type(uint32_t fits, VkMemoryPropertyFlags must, VkMemoryPropertyFlags better) const {
        for (VkMemoryPropertyFlags want : {must | better, must})
            for (uint32_t i = 0; i < memory.memoryTypeCount; i++)
                if (fits >> i & 1 && (memory.memoryTypes[i].propertyFlags & want) == want)
                    return (int)i;
        return -1;
    }
};

struct Buffer {
    VkBuffer buffer = VK_NULL_HANDLE;
    VkDeviceMemory memory = VK_NULL_HANDLE;
    // Where the processor sees it, if it does; and whether it has to be told of
    // what the chip did, and the other way round.
    void* seen = nullptr;
    bool tell = false;

    bool make(Device& d, size_t bytes, VkBufferUsageFlags use, VkMemoryPropertyFlags must,
              VkMemoryPropertyFlags better) {
        VkBufferCreateInfo b{VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO};
        b.size = bytes;
        b.usage = use;
        if (d.CreateBuffer(d.device, &b, nullptr, &buffer) != VK_SUCCESS) return false;
        VkMemoryRequirements needs;
        d.GetBufferMemoryRequirements(d.device, buffer, &needs);
        const int type = d.memory_type(needs.memoryTypeBits, must, better);
        if (type < 0) return false;
        VkMemoryAllocateInfo m{VK_STRUCTURE_TYPE_MEMORY_ALLOCATE_INFO};
        m.allocationSize = needs.size;
        m.memoryTypeIndex = (uint32_t)type;
        if (d.AllocateMemory(d.device, &m, nullptr, &memory) != VK_SUCCESS) return false;
        if (d.BindBufferMemory(d.device, buffer, memory, 0) != VK_SUCCESS) return false;
        if (!(must & VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT)) return true;
        tell = !(d.memory.memoryTypes[type].propertyFlags & VK_MEMORY_PROPERTY_HOST_COHERENT_BIT);
        return d.MapMemory(d.device, memory, 0, VK_WHOLE_SIZE, 0, &seen) == VK_SUCCESS;
    }
    // Written by the processor, or about to be read by it.
    bool sync(Device& d, bool written) const {
        if (!tell) return true;
        VkMappedMemoryRange r{VK_STRUCTURE_TYPE_MAPPED_MEMORY_RANGE};
        r.memory = memory;
        r.size = VK_WHOLE_SIZE;
        return (written ? d.FlushMappedMemoryRanges(d.device, 1, &r)
                        : d.InvalidateMappedMemoryRanges(d.device, 1, &r)) == VK_SUCCESS;
    }
    void free(Device& d) {
        if (buffer) d.DestroyBuffer(d.device, buffer, nullptr);
        if (memory) d.FreeMemory(d.device, memory, nullptr);
        *this = {};
    }
};

std::mutex named;
int drawing = 0;

}  // namespace

struct Gpu::Pictures {
    Device& d = Device::get();
    const int w, h, blocks;
    const size_t bytes;

    // A picture of the video, there and on its way.
    struct Picture {
        Buffer there, sent;
        int frame = -1;
        int users = 0;
        uint64_t last = 0;
    };
    struct Draw {
        Buffer blocks, made;
        VkCommandPool pool = VK_NULL_HANDLE;
        VkCommandBuffer commands = VK_NULL_HANDLE;
        VkDescriptorPool sets = VK_NULL_HANDLE;
        VkDescriptorSet set = VK_NULL_HANDLE;
        VkFence done = VK_NULL_HANDLE;
        bool busy = false;
    };
    std::mutex lock;
    Picture pictures[KEPT];
    Draw draws[DRAWS];
    uint64_t uses = 0;

    // Before the first picture, while that is compared, and after.
    enum Trust { UNTRIED, TRYING, GOOD, BAD };
    std::atomic<Trust> trust{UNTRIED};
    bool stuck = false;
    // How long the processor took for one, and the chip for the last few.
    double processor = 0;
    double taken = 0;
    int measured = 0;

    Pictures(int w, int h, int blocks)
        : w(w), h(h), blocks(blocks), bytes((size_t)w * h * 4) {}
    ~Pictures() {
        d.settle();
        give_up(nullptr);
        // (What a chip that hangs still uses stays.)
        if (stuck || d.state != Device::READY) return;
        for (Picture& p : pictures) {
            p.there.free(d);
            p.sent.free(d);
        }
        for (Draw& i : draws) {
            i.blocks.free(d);
            i.made.free(d);
            if (i.pool) d.DestroyCommandPool(d.device, i.pool, nullptr);
            if (i.sets) d.DestroyDescriptorPool(d.device, i.sets, nullptr);
            if (i.done) d.DestroyFence(d.device, i.done, nullptr);
        }
    }

    void rely() {
        std::lock_guard<std::mutex> l(named);
        trust = GOOD;
        drawing++;
        if (asked_for("any")) fprintf(stderr, "viddy_motion: %s draws\n", d.name);
    }
    void give_up(const char* why) {
        std::lock_guard<std::mutex> l(named);
        if (trust.exchange(BAD) == GOOD) drawing--;
        if (why) fprintf(stderr, "viddy_motion: the processor draws, as %s %s\n", d.name, why);
    }

    bool prepare(Draw& i) {
        if (i.done) return true;
        const VkBufferUsageFlags use = VK_BUFFER_USAGE_STORAGE_BUFFER_BIT;
        if (!i.blocks.make(d, (size_t)blocks * 20, use, VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT,
                           VK_MEMORY_PROPERTY_HOST_COHERENT_BIT) ||
            !i.made.make(d, bytes, use, VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT,
                         VK_MEMORY_PROPERTY_HOST_CACHED_BIT))
            return false;
        VkCommandPoolCreateInfo p{VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO};
        p.flags = VK_COMMAND_POOL_CREATE_RESET_COMMAND_BUFFER_BIT;
        p.queueFamilyIndex = d.family;
        if (d.CreateCommandPool(d.device, &p, nullptr, &i.pool) != VK_SUCCESS) return false;
        VkCommandBufferAllocateInfo c{VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO};
        c.commandPool = i.pool;
        c.level = VK_COMMAND_BUFFER_LEVEL_PRIMARY;
        c.commandBufferCount = 1;
        if (d.AllocateCommandBuffers(d.device, &c, &i.commands) != VK_SUCCESS) return false;
        const VkDescriptorPoolSize four{VK_DESCRIPTOR_TYPE_STORAGE_BUFFER, 4};
        VkDescriptorPoolCreateInfo s{VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO};
        s.maxSets = 1;
        s.poolSizeCount = 1;
        s.pPoolSizes = &four;
        if (d.CreateDescriptorPool(d.device, &s, nullptr, &i.sets) != VK_SUCCESS) return false;
        VkDescriptorSetAllocateInfo a{VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO};
        a.descriptorPool = i.sets;
        a.descriptorSetCount = 1;
        a.pSetLayouts = &d.set;
        if (d.AllocateDescriptorSets(d.device, &a, &i.set) != VK_SUCCESS) return false;
        VkFenceCreateInfo f{VK_STRUCTURE_TYPE_FENCE_CREATE_INFO};
        return d.CreateFence(d.device, &f, nullptr, &i.done) == VK_SUCCESS;
    }

    // Where a frame is or can be brought, taken for the caller; null if all are
    // in use.
    Picture* find(int frame) {
        Picture* p = nullptr;
        for (Picture& i : pictures)
            if (i.frame == frame) p = &i;
        if (!p) {
            for (Picture& i : pictures)
                if (!i.users && (!p || i.last < p->last)) p = &i;
            if (!p) return nullptr;
            // (So that it is not found as what it was.)
            p->frame = -1;
        }
        p->users++;
        p->last = ++uses;
        return p;
    }

    bool bring(Picture& p, int frame, const uint32_t* from, VkCommandBuffer c) {
        if (p.frame == frame) return true;
        p.frame = -1;
        if (!p.there.buffer &&
            (!p.there.make(d, bytes,
                           VK_BUFFER_USAGE_STORAGE_BUFFER_BIT | VK_BUFFER_USAGE_TRANSFER_DST_BIT,
                           VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT, 0) ||
             !p.sent.make(d, bytes, VK_BUFFER_USAGE_TRANSFER_SRC_BIT,
                          VK_MEMORY_PROPERTY_HOST_VISIBLE_BIT,
                          VK_MEMORY_PROPERTY_HOST_COHERENT_BIT)))
            return false;
        memcpy(p.sent.seen, from, bytes);
        if (!p.sent.sync(d, true)) return false;
        const VkBufferCopy all{0, 0, bytes};
        d.CmdCopyBuffer(c, p.sent.buffer, p.there.buffer, 1, &all);
        p.frame = frame;
        return true;
    }

    // All but the wait for it. (Under the lock: what one brings, the next that is
    // sent may use.)
    bool send(const Between& b, Draw& i, Picture* const p[2], const int frames[2]) {
        if (!prepare(i)) return false;
        uint32_t* to = (uint32_t*)i.blocks.seen;
        const Between::Motion* motions[4] = {&b.to_left, &b.to_right, &b.before, &b.after};
        for (int n = 0; n < blocks; n++) {
            for (const Between::Motion* m : motions)
                *to++ = (uint32_t)(uint16_t)m->x[n] | (uint32_t)(uint16_t)m->y[n] << 16;
            *to++ = (uint32_t)b.hidden_left[n] | (uint32_t)b.hidden_right[n] << 16;
        }
        if (!i.blocks.sync(d, true)) return false;

        VkCommandBufferBeginInfo begin{VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO};
        begin.flags = VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT_BIT;
        if (d.BeginCommandBuffer(i.commands, &begin) != VK_SUCCESS) return false;
        if (!bring(*p[0], frames[0], b.left, i.commands) ||
            !bring(*p[1], frames[1], b.right, i.commands))
            return false;
        VkMemoryBarrier brought{VK_STRUCTURE_TYPE_MEMORY_BARRIER};
        brought.srcAccessMask = VK_ACCESS_TRANSFER_WRITE_BIT;
        brought.dstAccessMask = VK_ACCESS_SHADER_READ_BIT;
        d.CmdPipelineBarrier(i.commands, VK_PIPELINE_STAGE_TRANSFER_BIT,
                             VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT, 0, 1, &brought, 0, nullptr, 0,
                             nullptr);

        VkDescriptorBufferInfo buffers[4] = {{p[0]->there.buffer, 0, VK_WHOLE_SIZE},
                                             {p[1]->there.buffer, 0, VK_WHOLE_SIZE},
                                             {i.blocks.buffer, 0, VK_WHOLE_SIZE},
                                             {i.made.buffer, 0, VK_WHOLE_SIZE}};
        VkWriteDescriptorSet s{VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET};
        s.dstSet = i.set;
        s.descriptorCount = 4;
        s.descriptorType = VK_DESCRIPTOR_TYPE_STORAGE_BUFFER;
        s.pBufferInfo = buffers;
        d.UpdateDescriptorSets(d.device, 1, &s, 0, nullptr);

        const int32_t numbers[5] = {w, h, b.time, b.across, b.down};
        d.CmdBindPipeline(i.commands, VK_PIPELINE_BIND_POINT_COMPUTE, d.pipeline);
        d.CmdBindDescriptorSets(i.commands, VK_PIPELINE_BIND_POINT_COMPUTE, d.layout, 0, 1, &i.set,
                                0, nullptr);
        d.CmdPushConstants(i.commands, d.layout, VK_SHADER_STAGE_COMPUTE_BIT, 0, sizeof numbers,
                           numbers);
        d.CmdDispatch(i.commands, (uint32_t)(w + 7) / 8, (uint32_t)(h + 7) / 8, 1);
        VkMemoryBarrier made{VK_STRUCTURE_TYPE_MEMORY_BARRIER};
        made.srcAccessMask = VK_ACCESS_SHADER_WRITE_BIT;
        made.dstAccessMask = VK_ACCESS_HOST_READ_BIT;
        d.CmdPipelineBarrier(i.commands, VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT,
                             VK_PIPELINE_STAGE_HOST_BIT, 0, 1, &made, 0, nullptr, 0, nullptr);
        if (d.EndCommandBuffer(i.commands) != VK_SUCCESS) return false;
        VkSubmitInfo go{VK_STRUCTURE_TYPE_SUBMIT_INFO};
        go.commandBufferCount = 1;
        go.pCommandBuffers = &i.commands;
        std::lock_guard<std::mutex> l(d.submitting);
        return d.QueueSubmit(d.queue, 1, &go, i.done) == VK_SUCCESS;
    }

    bool draw(const Between& b, int l, int r, uint32_t* out) {
        const int frames[2] = {l, r};
        Draw* i = nullptr;
        Picture* p[2] = {};
        bool sent = false;
        {
            std::lock_guard<std::mutex> g(lock);
            for (Draw& each : draws)
                if (!each.busy) i = &each;
            if (!i || trust == BAD) return false;
            p[0] = find(l);
            p[1] = p[0] ? find(r) : nullptr;
            if (!p[1]) {
                if (p[0]) p[0]->users--;
                return false;
            }
            i->busy = true;
            sent = send(b, *i, p, frames);
        }
        const VkResult w =
            sent ? d.WaitForFences(d.device, 1, &i->done, VK_TRUE, PATIENCE) : VK_NOT_READY;
        const bool ok = w == VK_SUCCESS && i->made.sync(d, false) &&
                        d.ResetFences(d.device, 1, &i->done) == VK_SUCCESS;
        if (ok) memcpy(out, i->made.seen, bytes);
        {
            std::lock_guard<std::mutex> g(lock);
            // (Never again, if it failed.)
            if (sent && !ok) stuck = true;
            i->busy = !ok;
            p[0]->users--;
            p[1]->users--;
        }
        if (!ok) give_up("failed");
        return ok;
    }
};

Gpu::Gpu(int w, int h, int blocks) : all(new Pictures(w, h, blocks)) { all->d.begin(); }
Gpu::~Gpu() = default;

bool Gpu::draw(const Between& b, int l, int r, uint32_t* out) {
    Pictures& a = *all;
    if (a.d.state != Device::READY) return false;
    if (a.trust == Pictures::GOOD) {
        const auto start = Clock::now();
        if (!a.draw(b, l, r, out)) return false;
        const double took = since(start);
        bool slow = false;
        {
            std::lock_guard<std::mutex> g(a.lock);
            a.taken += took;
            if (++a.measured == 16) {
                slow = a.taken > 16 * a.processor && !asked_for("any");
                a.taken = 0;
                a.measured = 0;
            }
        }
        if (slow) a.give_up("is slower");
        return true;
    }
    auto untried = Pictures::UNTRIED;
    if (!a.trust.compare_exchange_strong(untried, Pictures::TRYING)) return false;
    // The first is made on both. A chip or driver that has it wrong is not used.
    const auto start = Clock::now();
    b.draw(out);
    a.processor = since(start);
    const VkPhysicalDeviceLimits& most = a.d.limits;
    if (a.bytes > most.maxStorageBufferRange ||
        (uint32_t)std::max(a.w, a.h) / 8 + 1 > std::min(most.maxComputeWorkGroupCount[0],
                                                       most.maxComputeWorkGroupCount[1])) {
        a.give_up("takes no picture this large");
        return true;
    }
    std::vector<uint32_t> same((size_t)a.w * a.h);
    if (a.draw(b, l, r, same.data())) {
        if (memcmp(same.data(), out, a.bytes))
            a.give_up("draws something else");
        else
            a.rely();
    }
    return true;
}

const char* Gpu::name() {
    std::lock_guard<std::mutex> l(named);
    return drawing > 0 ? Device::get().name : nullptr;
}
