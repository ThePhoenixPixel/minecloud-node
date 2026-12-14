#[derive(Debug, Clone, PartialEq)]
pub enum CloudErrorKind {
    /// Default
    Null,

    /// 1x.xxx system
    CantReadFileToString,
    CantParseToValue,
    DeserializationError,
    CantCreateDownloadClient,
    DownloadFailed,
    CantFindSoftware,

    /// 11.xxx Directory
    PathServe,
    CantCreateSoftwareConfigPath,
    CantReadSoftwareConfigDir,
    CantWriteFile,

    /// 12.xxx network
    NextFreePortNotFound,

    /// 13.xxx api internal
    CantSerializeOutgoingMsg,
    CantSendWSAnswer,

    /// 2x.xxx CloudSystem
    CantFetchSoftwareIndex,
    CantParseSoftwareIndex,
    CantDownloadSoftwareConfig,
    CantCreateTaskFolder,
    CantCreateTemplateFolder,
    CantCreateGroupFolder,
    CantCreateServiceTempFolder,
    CantCreateServiceStaticFolder,
    CantCreateSoftwareFolder,
    CantCreateClusterFolder,

    /// 21.xxx Task
    TaskNotFound,
    TaskAlreadyExists,
    CantSerializeTask,
    CantCreateTaskFile,
    CantWriteTaskFile,
    NodeNotFoundInTask,

    /// 22.xxx Template
    TemplateNotFound,
    GroupTemplateNotFound,

    /// 3x.xxx Service
    /// 31.xxx Not Found
    ServiceNotFound,
    CantCreateServiceFolder,
    CantCopyGroupTemplateToNewServiceFolder,
    CantCopyTemplateToNewServiceFolder,
    CantCreateSystemPluginPath,
    CantFindSystemPlugin,
    CantFindSoftwareFile,
    CantCopySystemPlugin,
    CantCopySoftwareLib,
    CantStartServiceLocal,

    CantFindIPConfigFilePath,
    CantWriteIP,

    CantFindPortConfigFilePath,
    CantWritePort,

    CantCopySoftware,

    CantCreateSTDOUTFile,
    CantCreateSTDERRFile,

    CantStartServer,
    CantSendShutdownRequest,
    CantConvertServerFilePathToString,
    CantSerializeServiceInfo,

    ///6x.xxx
    DatabaseError,
    CantRegisterPlayer,

    CantDBCreateConnection,
    CantDBGetConnection,
    CantConnectToDatabase,
    CantExecuteSql,
    CantCreateDBRecord,
    CantUpdateDBRecord,
    CantDeleteDBRecord,
    CantGetSchema,
    CantCreateTable,
    CantDBGetRecords,

    CantFindServiceFromUUID,
    CantFindTaskFromName,
    CantFindGroupFromName,

    CantBindAddress,
    CantStartAPIServer,
    /// 9.xxx
    /// Internal System
    IoError,
    Internal,
}

impl CloudErrorKind {
    pub fn code(&self) -> u32 {
        match self {
            CloudErrorKind::CantParseToValue => 10002,
            // 10.xxx Directory
            CloudErrorKind::NextFreePortNotFound => 120001,

            // 2x.xxx CloudSystem

            // 21.xxx Task
            // 21.1xx NotFound
            CloudErrorKind::TaskNotFound => 210000,

            // 22.xxxx Template
            // 22.1.xx NotFound
            CloudErrorKind::TemplateNotFound => 221000,

            // 3x.xxx Service
            // 30.1xx NotFound
            CloudErrorKind::ServiceNotFound => 310000,

            //6x.xxx
            CloudErrorKind::CantDBCreateConnection => 60001,
            CloudErrorKind::CantDBGetConnection => 60002,
            CloudErrorKind::CantConnectToDatabase => 60003,
            CloudErrorKind::CantExecuteSql => 60004,
            CloudErrorKind::CantCreateDBRecord => 60005,
            //7x.xxx Node API
            CloudErrorKind::CantFindServiceFromUUID => 310001,

            // 9.xxx
            // Internal System
            CloudErrorKind::IoError => 999999,
            CloudErrorKind::Internal => 900000,

            // Default
            _ => 0,
        }
    }

    pub fn message(&self) -> &'static str {
        match self {
            CloudErrorKind::NextFreePortNotFound => "Next Free Port nicht gefunden",
            CloudErrorKind::TaskNotFound => "Task nicht gefunden",
            CloudErrorKind::ServiceNotFound => "Service nicht gefunden",
            CloudErrorKind::TemplateNotFound => "Template nicht gefunden",
            CloudErrorKind::IoError => "IO Fehler",
            CloudErrorKind::Internal => "Interner Fehler",
            _ => "NUll",
        }
    }
}
