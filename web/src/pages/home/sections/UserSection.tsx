import UserActionCard from './UserActionCard'
import './UserSection.css'
import RenameUserSection from './RenameUserSection'
import PictureActivity from './PictureActivity'
import type { CurrentUser } from '../../../App'
import Button from '../../../component/button'
import Dialog from '../../../component/dialog'
import InputField from '../../../component/input-field'
import SelectField from '../../../component/select-field'
import type { SelectFieldOption, SelectFieldValue } from '../../../component/select-field'

type UserSectionProps = {
  currentUser: CurrentUser | null | undefined
  onCurrentUserChange: (user: CurrentUser) => void
  isAdminUser: boolean
  canRegisterUser: boolean
  canUpdateUserRole: boolean
  onLogout: () => void
  openSelfPasswordDialog: () => void
  openResetPasswordDialog: () => void
  openUpdateRoleDialog: () => void
  openRegisterDialog: () => void
  isSelfPasswordDialogOpen: boolean
  closeSelfPasswordDialog: () => void
  isSavingSelfPassword: boolean
  selfPasswordOld: string
  setSelfPasswordOld: (value: string) => void
  selfPasswordNext: string
  setSelfPasswordNext: (value: string) => void
  selfPasswordError: string
  handleChangeSelfPassword: () => Promise<void>
  isResetPasswordDialogOpen: boolean
  closeResetPasswordDialog: () => void
  isResettingPassword: boolean
  resetPasswordUsername: string
  setResetPasswordUsername: (value: string) => void
  resetPasswordNext: string
  setResetPasswordNext: (value: string) => void
  resetPasswordError: string
  handleResetPassword: () => Promise<void>
  isUpdateRoleDialogOpen: boolean
  closeUpdateRoleDialog: () => void
  isUpdatingRole: boolean
  updateRoleUsername: string
  setUpdateRoleUsername: (value: string) => void
  updateRoleValue: string
  setUpdateRoleValue: (value: string) => void
  updateRoleError: string
  handleUpdateRole: () => Promise<void>
  roleOptions: SelectFieldOption[]
  isRegisterDialogOpen: boolean
  closeRegisterDialog: () => void
  isRegistering: boolean
  registerUsername: string
  setRegisterUsername: (value: string) => void
  registerPassword: string
  setRegisterPassword: (value: string) => void
  registerError: string
  handleRegisterUser: () => Promise<void>
}

const actionLabels: Record<string, string> = {
  upload_image: '上传图片', register_user: '创建用户', update_user_role: '修改用户身份',
  update_username: '修改用户名', manage_channels: '管理渠道', edit: '编辑图片',
  update_source_url: '修改来源链接', add_tag: '管理标签', batch_add_tag: '批量管理标签', delete: '删除图片'
}
const roleLabels: Record<string, string> = { ADMIN: '管理员', MANAGER: '管理者', USER: '用户', VISITOR: '访客' }

export default function UserSection(props: UserSectionProps) {
  const {
    currentUser,
    onCurrentUserChange,
    isAdminUser,
    canRegisterUser,
    canUpdateUserRole,
    onLogout,
    openSelfPasswordDialog,
    openResetPasswordDialog,
    openUpdateRoleDialog,
    openRegisterDialog,
    isSelfPasswordDialogOpen,
    closeSelfPasswordDialog,
    isSavingSelfPassword,
    selfPasswordOld,
    setSelfPasswordOld,
    selfPasswordNext,
    setSelfPasswordNext,
    selfPasswordError,
    handleChangeSelfPassword,
    isResetPasswordDialogOpen,
    closeResetPasswordDialog,
    isResettingPassword,
    resetPasswordUsername,
    setResetPasswordUsername,
    resetPasswordNext,
    setResetPasswordNext,
    resetPasswordError,
    handleResetPassword,
    isUpdateRoleDialogOpen,
    closeUpdateRoleDialog,
    isUpdatingRole,
    updateRoleUsername,
    setUpdateRoleUsername,
    updateRoleValue,
    setUpdateRoleValue,
    updateRoleError,
    handleUpdateRole,
    roleOptions,
    isRegisterDialogOpen,
    closeRegisterDialog,
    isRegistering,
    registerUsername,
    setRegisterUsername,
    registerPassword,
    setRegisterPassword,
    registerError,
    handleRegisterUser
  } = props

  return (
    <section className="home__panel home__panel--user">
      <div className="user-page">
        <section className="user-profile" aria-label="账号信息">
          <div className="user-profile__identity">
            <span className="user-profile__avatar" aria-hidden="true">{Array.from(currentUser?.username?.trim() || '?')[0].toLocaleUpperCase()}</span>
            <div className="user-profile__name"><strong>{currentUser?.username ?? '—'}</strong><span className="user-profile__role">{roleLabels[currentUser?.role ?? ''] ?? currentUser?.role ?? '—'}</span></div>
            <Button variant="danger" onClick={onLogout}>退出登录</Button>
          </div>
          <div className="user-profile__permissions">
            <span className="user-profile__caption">权限</span>
            <div className="user-profile__tags">
              {currentUser?.allowed_actions?.length ? currentUser.allowed_actions.map((action) => (
                <span key={action} className="user-profile__tag" title={action}>{actionLabels[action] ?? action}</span>
              )) : <span className="user-profile__empty">暂无权限项</span>}
            </div>
          </div>
        </section>
        <PictureActivity />
        <section className="user-page__group" aria-labelledby="user-account-actions">
          <h3 id="user-account-actions">账号安全</h3>
          <div className="user-page__grid">
            <RenameUserSection currentUser={currentUser} onCurrentUserChange={onCurrentUserChange} onUnauthorized={onLogout} />
            <UserActionCard icon="password" label="修改自己的密码" buttonLabel="修改密码" onClick={openSelfPasswordDialog} />
          </div>
        </section>
        <section className="user-page__group" aria-labelledby="user-management-actions">
          <h3 id="user-management-actions">用户管理</h3>
          <div className="user-page__grid">
            <UserActionCard icon="reset" label="重置他人密码" buttonLabel="重置密码" disabled={!isAdminUser} onClick={openResetPasswordDialog} />
            <UserActionCard icon="role" label="修改用户身份" buttonLabel="修改身份" disabled={!canUpdateUserRole} onClick={openUpdateRoleDialog} />
            <UserActionCard icon="add" label="注册新用户" buttonLabel="创建用户" disabled={!canRegisterUser} onClick={openRegisterDialog} />
          </div>
        </section>
      </div>
      <Dialog
        open={isSelfPasswordDialogOpen}
        title="修改自己的密码"
        description="修改当前账号密码。"
        onClose={closeSelfPasswordDialog}
        closeOnOverlay={!isSavingSelfPassword}
        closeOnEsc={!isSavingSelfPassword}
        actions={[
          {
            key: 'cancel',
            label: '取消',
            variant: 'neutral',
            status: isSavingSelfPassword ? 'disabled' : 'normal',
            onClick: closeSelfPasswordDialog
          },
          {
            key: 'confirm',
            label: '确认修改',
            variant: 'primary',
            status: isSavingSelfPassword ? 'loading' : 'normal',
            onClick: () => void handleChangeSelfPassword()
          }
        ]}
      >
        <div className="home__user-form">
          <InputField
            type="password"
            value={selfPasswordOld}
            onChange={(event) => setSelfPasswordOld(event.target.value)}
            placeholder="输入旧密码"
            leftText="旧密码"
          />
          <InputField
            type="password"
            value={selfPasswordNext}
            onChange={(event) => setSelfPasswordNext(event.target.value)}
            placeholder="输入新密码"
            leftText="新密码"
          />
          {selfPasswordError ? <p className="home__error">{selfPasswordError}</p> : null}
        </div>
      </Dialog>
      <Dialog
        open={isResetPasswordDialogOpen}
        title="重置他人密码"
        description="管理员为其他用户重置密码。"
        onClose={closeResetPasswordDialog}
        closeOnOverlay={!isResettingPassword}
        closeOnEsc={!isResettingPassword}
        actions={[
          {
            key: 'cancel',
            label: '取消',
            variant: 'neutral',
            status: isResettingPassword ? 'disabled' : 'normal',
            onClick: closeResetPasswordDialog
          },
          {
            key: 'confirm',
            label: '确认重置',
            variant: 'primary',
            status: isResettingPassword ? 'loading' : 'normal',
            onClick: () => void handleResetPassword()
          }
        ]}
      >
        <div className="home__user-form">
          <InputField
            value={resetPasswordUsername}
            onChange={(event) => setResetPasswordUsername(event.target.value)}
            placeholder="输入用户名"
            leftText="用户名"
          />
          <InputField
            type="password"
            value={resetPasswordNext}
            onChange={(event) => setResetPasswordNext(event.target.value)}
            placeholder="输入新密码"
            leftText="新密码"
          />
          {resetPasswordError ? <p className="home__error">{resetPasswordError}</p> : null}
        </div>
      </Dialog>
      <Dialog
        open={isUpdateRoleDialogOpen}
        title="修改用户身份"
        description="管理员可修改目标用户的角色。"
        onClose={closeUpdateRoleDialog}
        closeOnOverlay={!isUpdatingRole}
        closeOnEsc={!isUpdatingRole}
        actions={[
          {
            key: 'cancel',
            label: '取消',
            variant: 'neutral',
            status: isUpdatingRole ? 'disabled' : 'normal',
            onClick: closeUpdateRoleDialog
          },
          {
            key: 'confirm',
            label: '确认修改',
            variant: 'primary',
            status: isUpdatingRole ? 'loading' : 'normal',
            onClick: () => void handleUpdateRole()
          }
        ]}
      >
        <div className="home__user-form">
          <InputField
            value={updateRoleUsername}
            onChange={(event) => setUpdateRoleUsername(event.target.value)}
            placeholder="输入用户名"
            leftText="用户名"
          />
          <SelectField
            options={roleOptions}
            value={updateRoleValue}
            mode="single"
            onChange={(next: SelectFieldValue) => {
              const value = Array.isArray(next) ? (next[0] ?? '3') : (next || '3')
              setUpdateRoleValue(value)
            }}
            placeholder="选择角色"
            searchPlaceholder="搜索角色"
            leftText="角色"
          />
          {updateRoleError ? <p className="home__error">{updateRoleError}</p> : null}
        </div>
      </Dialog>
      <Dialog
        open={isRegisterDialogOpen}
        title="注册新用户"
        description="管理员创建新用户账号，默认角色为 USER。"
        onClose={closeRegisterDialog}
        closeOnOverlay={!isRegistering}
        closeOnEsc={!isRegistering}
        actions={[
          {
            key: 'cancel',
            label: '取消',
            variant: 'neutral',
            status: isRegistering ? 'disabled' : 'normal',
            onClick: closeRegisterDialog
          },
          {
            key: 'confirm',
            label: '创建用户',
            variant: 'primary',
            status: isRegistering ? 'loading' : 'normal',
            onClick: () => void handleRegisterUser()
          }
        ]}
      >
        <div className="home__user-form">
          <InputField
            value={registerUsername}
            onChange={(event) => setRegisterUsername(event.target.value)}
            placeholder="输入用户名"
            leftText="用户名"
          />
          <InputField
            type="password"
            value={registerPassword}
            onChange={(event) => setRegisterPassword(event.target.value)}
            placeholder="输入密码"
            leftText="密码"
          />
          {registerError ? <p className="home__error">{registerError}</p> : null}
        </div>
      </Dialog>
    </section>
  )
}
